//! `floret-cli`: command-line access to a Floret library for scripts and AI
//! agents.

#![warn(dead_code_pub_in_binary)]

mod args;
mod commands;
mod context;
mod error;
mod output;
mod setup;

use std::ffi::OsString;
use std::io::{self, BufRead as _, IsTerminal as _, Read};
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use clap::Parser as _;
use floret_mcp::{ChangeEvent, McpService, ServiceOptions};
use floret_platform::single_instance::InstanceMessage;
use tracing_subscriber::EnvFilter;

use crate::args::{Cli, Command, CreateArgs, NoteCommand, SetupCommand};
use crate::commands::CommandOutput;
use crate::context::{Context, NotifyMode};
use crate::error::{CliError, CliResult, ErrorKind};

/// How long `note create` waits for a text that somebody may have piped in without
/// `--stdin`. With that, it waits for as long as it takes.
const PIPE_PATIENCE: Duration = Duration::from_secs(2);

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().collect();
    let mut cli = match parse_cli(&args) {
        Ok(cli) => cli,
        Err(code) => return code,
    };

    // Handle `floret-cli mcp` before locking stdin or formatting reports so
    // stdout remains strictly pure JSON-RPC 2.0 and `run_process_stdio` owns
    // the sole stdin/stdout locks.
    if let Command::Mcp { read_only } = cli.command {
        let options = ServiceOptions {
            home: cli.home,
            data_dir: cli.data_dir,
            read_only,
        };
        return match run_mcp(&options, cli.no_notify, cli.instance_key) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => report_error(&error, cli.json),
        };
    }

    let is_tty = io::stdin().is_terminal();
    if !is_tty && let Some(create) = create_without_body(&mut cli.command) {
        match has_piped_text(PIPE_PATIENCE) {
            Some(has_text) => create.body.stdin = has_text,
            None if create.title.is_none() => {
                let error = CliError::usage(
                    "nothing to write: pass --title, --body or --body-file, or --stdin to wait for text that is piped in",
                );
                return report_error(&error, cli.json);
            }
            None => {
                if !cli.json {
                    output::stderr(
                        "floret-cli: nothing has been piped in yet; pass --stdin to wait for it\n",
                    );
                }
                // Not stdin, which is still being waited for.
                return run_parsed(cli, &mut io::empty(), is_tty);
            }
        }
    }
    run_parsed(cli, &mut io::stdin().lock(), is_tty)
}

fn create_without_body(command: &mut Command) -> Option<&mut CreateArgs> {
    match command {
        Command::Note(NoteCommand::Create(args)) if !args.body.is_given() => Some(args),
        _ => None,
    }
}

/// Whether text is piped into this program. `None` if nobody has written any for as long as
/// `patience`, nor closed the pipe: programs that start others often leave it open and do
/// neither, so to read until its end could take forever. The text itself stays in stdin.
fn has_piped_text(patience: Duration) -> Option<bool> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        // Whoever reads the text comes across an error again, and reports it.
        let is_empty = io::stdin().lock().fill_buf().is_ok_and(<[u8]>::is_empty);
        sender.send(!is_empty).ok();
    });
    receiver.recv_timeout(patience).ok()
}

fn parse_cli(args: &[OsString]) -> Result<Cli, ExitCode> {
    let wants_json = has_json_flag(args);
    match Cli::try_parse_from(args) {
        Ok(cli) => Ok(cli),
        Err(error) => {
            if !error.use_stderr() {
                return Err(print_output(&error.render().to_string(), wants_json));
            }
            if wants_json {
                let err = CliError::usage(error.to_string().trim().to_owned());
                output::stderr(&output::json_text(&err.to_json()));
            } else {
                output::stderr(&error.render().to_string());
            }
            Err(ExitCode::from(2))
        }
    }
}

fn run_parsed(cli: Cli, stdin: &mut impl Read, stdin_is_tty: bool) -> ExitCode {
    let json_mode = cli.json;
    if stdin_is_tty && command_reads_stdin(&cli.command) {
        let error = CliError::usage(
            "`--stdin` cannot read from an interactive terminal; pipe input or pass --body / --body-file",
        );
        return report_error(&error, json_mode);
    }

    let pinned_data_dir = cli.data_dir.is_some();
    let outcome = match cli.command {
        // Before a library is opened, which would create a missing one.
        Command::Setup(SetupCommand::Path(setup)) => setup::path(setup).map(CommandOutput::Report),
        Command::Setup(SetupCommand::Mcp(setup)) => setup::mcp(setup).map(CommandOutput::Report),
        Command::Setup(SetupCommand::Data(setup)) => {
            let options = setup::data::Options {
                home: cli.home,
                data_dir: cli.data_dir,
                no_notify: cli.no_notify,
                instance_key: cli.instance_key,
            };
            setup::data::run(setup, options, stdin, stdin_is_tty).map(CommandOutput::Report)
        }
        command => Context::open(
            cli.home.as_deref(),
            cli.data_dir.as_deref(),
            cli.no_notify,
            cli.instance_key,
        )
        .and_then(|ctx| commands::run(command, &ctx, stdin)),
    };

    match outcome {
        Ok(CommandOutput::Raw(raw)) => print_output(&raw, json_mode),
        Ok(CommandOutput::Report(report)) if json_mode => {
            print_output(&output::json_text(&report.json), json_mode)
        }
        Ok(CommandOutput::Report(report)) => print_output(&report.text, json_mode),
        Err(error) if pinned_data_dir => report_error(&error.with_pinned_data_dir(), json_mode),
        Err(error) => report_error(&error, json_mode),
    }
}

/// Writes a successful run's output; failing to is the run failing.
fn print_output(text: &str, json_mode: bool) -> ExitCode {
    match output::stdout(text) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let error = CliError::new(ErrorKind::Io, format!("failed to write output: {error}"));
            report_error(&error, json_mode)
        }
    }
}

/// Serves MCP on stdin and stdout until the client closes them.
fn run_mcp(
    options: &ServiceOptions,
    no_notify: bool,
    instance_key: Option<String>,
) -> CliResult<()> {
    log_to_stderr();
    let service = McpService::open(options)?;
    let app = NotifyMode::resolve(
        options.home.as_deref(),
        options.data_dir.as_deref(),
        &service.data_dir(),
        no_notify,
        instance_key,
    );
    let service = service.with_notifier(move |event: &ChangeEvent| {
        app.notify(&instance_message(event))
            .unwrap_or_else(|error| {
                tracing::warn!(?event, %error, "failed to notify the running Floret app");
                false
            })
    });
    floret_mcp::run_process_stdio(&service).map_err(|error| {
        CliError::new(
            ErrorKind::Io,
            format!("MCP stdio transport failed: {error}"),
        )
    })
}

/// Only for the MCP server, which runs unattended for hours. Any other command
/// says what went wrong in its result, and scripts parse its stderr.
fn log_to_stderr() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .with_ansi(false)
        .with_env_filter(filter)
        // A client may close its end of stderr and stay connected. Reporting
        // the failed write, the default, would then panic in `eprintln!`.
        .log_internal_errors(false)
        .init();
}

/// What the running app is told about `event`.
fn instance_message(event: &ChangeEvent) -> InstanceMessage {
    match event {
        ChangeEvent::Reload => InstanceMessage::Reload,
        ChangeEvent::OpenTile(id) => InstanceMessage::OpenTile(id.to_string()),
        ChangeEvent::CloseTile(id) => InstanceMessage::CloseTile(id.to_string()),
        ChangeEvent::OpenMain(Some(id)) => InstanceMessage::FocusNote(id.to_string()),
        ChangeEvent::OpenMain(None) => InstanceMessage::Activate,
    }
}

fn report_error(error: &CliError, json_mode: bool) -> ExitCode {
    if json_mode {
        output::stderr(&output::json_text(&error.to_json()));
    } else {
        output::stderr(&format!("floret-cli: {error}\n"));
    }
    ExitCode::from(error.kind.exit_code())
}

fn command_reads_stdin(command: &Command) -> bool {
    matches!(
        command,
        Command::Note(
            NoteCommand::Create(CreateArgs {
                body: args::BodySource { stdin: true, .. },
                ..
            }) | NoteCommand::Update(args::UpdateArgs {
                body: args::BodySource { stdin: true, .. },
                ..
            }) | NoteCommand::Append(args::AppendArgs { stdin: true, .. })
        )
    )
}

/// Checks whether `--json` was passed before `--`, so clap usage errors can
/// still be formatted as JSON when the caller asked for JSON.
fn has_json_flag(args: &[OsString]) -> bool {
    for arg in args.iter().skip(1) {
        if arg == "--" {
            return false;
        }
        if arg == "--json" {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_process(
        args: impl IntoIterator<Item = OsString>,
        stdin: &mut impl Read,
        stdin_is_tty: bool,
    ) -> ExitCode {
        let args: Vec<OsString> = args.into_iter().collect();
        let cli = match parse_cli(&args) {
            Ok(cli) => cli,
            Err(code) => return code,
        };
        run_parsed(cli, stdin, stdin_is_tty)
    }

    #[test]
    fn json_flag_detection_stops_at_double_dash() {
        let to_os = |slice: &[&str]| slice.iter().map(OsString::from).collect::<Vec<_>>();
        assert!(has_json_flag(&to_os(&["floret-cli", "--json", "info"])));
        assert!(has_json_flag(&to_os(&[
            "floret-cli",
            "note",
            "list",
            "--json"
        ])));
        assert!(!has_json_flag(&to_os(&[
            "floret-cli",
            "note",
            "append",
            "abcd",
            "--",
            "--json"
        ])));
        assert!(!has_json_flag(&to_os(&["floret-cli", "info"])));
    }

    #[test]
    fn stdin_flag_is_rejected_when_stdin_is_a_terminal() {
        let mut cursor = io::Cursor::new(Vec::<u8>::new());
        for argv in [
            vec!["floret-cli", "note", "create", "--stdin"],
            vec!["floret-cli", "note", "update", "0193abcd", "--stdin"],
            vec!["floret-cli", "note", "append", "0193abcd", "--stdin"],
        ] {
            let code = run_process(argv.into_iter().map(OsString::from), &mut cursor, true);
            assert_eq!(code, ExitCode::from(2));
        }
    }
}
