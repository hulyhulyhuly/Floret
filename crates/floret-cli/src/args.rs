//! Command-line grammar.

#![expect(
    clippy::doc_markdown,
    reason = "clap prints these comments as they are"
)]

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use floret_core::groups::GroupLayout;
use floret_core::model::{NoteColor, NoteKind, PRESET_NAMES};
use floret_platform::ai_clients::AiClient;
use jiff::Timestamp;

const ID_HELP: &str = "Note id: the full UUID or a unique prefix of at least 4 hex digits";
const TARGET_HELP: &str = "Id of the note the link leads to, given like <ID>";
const BOARD_HELP: &str = "The board: its name, or its id or the beginning of that";
const IF_UNMODIFIED_HELP: &str = "Fail with exit code 4, changing nothing, if the note's content \
     was edited after this RFC 3339 time (its `updated_at` from an earlier read)";

const VERSION_HELP: &str = "Version to use: its `saved_at` time as `note history <ID>` prints it";

const SEARCH_HELP: &str = "Search query; every clause must match (case-insensitive): words, \
     \"quoted phrases\", #tag or tag:x, color:gray, is:pinned, is:tile, has:todo|open|done, \
     has:links, links:<id>, cat:x or category:x. A leading - negates (-v excludes notes \
     containing v); quote to search literally (the quotes must reach floret-cli, e.g. '\"-v\"')";

/// `what` and the colors there are.
fn color_help(what: &str) -> String {
    format!("{what}: {PRESET_NAMES}, or a code such as '#7c3aed'")
}

#[derive(Debug, Parser)]
#[command(
    name = "floret-cli",
    version,
    about = "Read and change Floret notes from scripts and AI agents.",
    long_about = "Read and change Floret notes from scripts and AI agents.\n\n\
        Works on the same notes as the Floret app, whether it runs or not; a running \
        app is told about every change and shows it at once.\n\n\
        Exit codes: 0 success, 1 I/O or internal error, 2 usage or invalid input, \
        3 note/version/category/task not found or ambiguous id, 4 conflict (--if-unmodified-since, or \
        `setup` would replace something that is not Floret's or needs the app to be closed), \
        5 busy (data folder locked or moved; retryable), 6 Floret app is not running. \
        A library moved away from --data-dir exits 1 instead: pass the new folder.",
    propagate_version = true
)]
pub struct Cli {
    /// Print results as JSON on stdout, and errors as JSON on stderr
    #[arg(long, global = true)]
    pub json: bool,

    /// Folder holding Floret's settings and notes, as FLORET_HOME does
    /// [default: FLORET_HOME, else what `setup data status` shows]
    #[arg(long, global = true, value_name = "PATH")]
    pub home: Option<PathBuf>,

    /// Notes folder to use, ignoring the one in the settings
    #[arg(long, global = true, value_name = "PATH")]
    pub data_dir: Option<PathBuf>,

    /// Do not tell a running Floret app about changes
    #[arg(long, global = true)]
    pub no_notify: bool,

    /// Single-instance key of the app to notify (tests run their own)
    #[arg(long, global = true, value_name = "KEY", hide = true)]
    pub instance_key: Option<String>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show the version and the folders in use
    Info,
    /// List, read, create, change and delete notes
    #[command(subcommand)]
    Note(NoteCommand),
    /// List and tick Markdown task checkboxes (`- [ ] ...`)
    #[command(subcommand)]
    Task(TaskCommand),
    /// List, create, rename and delete categories
    #[command(subcommand)]
    Category(CategoryCommand),
    /// Show or close notes as desktop tiles
    #[command(subcommand)]
    Tile(TileCommand),
    /// List, add and remove links between notes
    ///
    /// A link starts at one note and leads to another. It is kept next to the
    /// text of the note, or is a part of that: [[Title]] or
    /// [words](floret://note/ID). Only an edit of the text changes the latter.
    #[command(subcommand)]
    Link(LinkCommand),
    /// List boards, and take them to other programs and back
    ///
    /// A board has cards of notes on a plane, with lines for the links between
    /// them. The notes are not a part of it.
    #[command(subcommand)]
    Board(BoardCommand),
    /// Run the Model Context Protocol (MCP) stdio server for AI agents
    ///
    /// Stdout carries only protocol messages. Logs go to stderr; RUST_LOG
    /// filters them [default: warn], for example RUST_LOG=floret=debug.
    Mcp {
        /// Refuse every write and expose only read-only tools
        #[arg(long)]
        read_only: bool,
    },
    /// Set up your terminal and AI tools for floret-cli, and where your notes are
    #[command(subcommand)]
    Setup(SetupCommand),
}

#[derive(Debug, Subcommand)]
pub enum SetupCommand {
    /// Put this floret-cli on your PATH, so that a terminal finds it
    ///
    /// On Windows its folder is added to the Path variable of your account. On
    /// macOS and Linux a link is made in ~/.local/bin, or in another folder that
    /// is on your PATH.
    Path(PathSetup),
    /// Register the MCP server (`floret-cli mcp`) with your AI tools
    ///
    /// Works through the command line of each tool: Claude Code (claude), Codex
    /// CLI (codex), Antigravity CLI (agy) and Gemini CLI (gemini).
    #[command(subcommand)]
    Mcp(McpSetup),
    /// Show, move or delete your settings and notes as a whole
    ///
    /// On Windows they are in the folder `data` next to floret-cli. Floret 1.0 had
    /// them in %APPDATA%\floret, where they stay until they are moved. On macOS
    /// and Linux the system says where they belong.
    #[command(subcommand)]
    Data(DataSetup),
}

#[derive(Debug, Args)]
pub struct PathSetup {
    #[command(subcommand)]
    pub action: PathAction,

    /// Registry key to use instead of the user's environment (tests make their own)
    #[arg(long, global = true, value_name = "KEY", hide = true)]
    pub environment_key: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum PathAction {
    /// Add it, unless it is there already
    Add,
    /// Take away what `add` did, and nothing else
    Remove,
    /// Show whether a new terminal finds this floret-cli
    Status,
}

#[derive(Debug, Subcommand)]
pub enum McpSetup {
    /// Register this floret-cli, also in place of another copy of it
    Add(ClientArgs),
    /// Remove the registration of this floret-cli
    Remove(ClientArgs),
    /// Show which tools are installed and what they run
    Status(ClientArgs),
    /// Print the JSON that other MCP clients take in their settings
    Config,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum DataSetup {
    /// Show where settings and notes are, and how many notes there are
    Status,
    /// Move them into the folder of Floret (Windows)
    ///
    /// Floret must not be running. Notes in a folder that you have chosen in the
    /// settings stay there.
    Move {
        /// Delete the old files for good instead of moving them to the trash
        #[arg(long)]
        permanent: bool,
    },
    /// Delete all settings and notes for good
    ///
    /// For uninstalling Floret, which must not be running. Asks before it does so.
    /// Notes in a folder that you have chosen in the settings stay there.
    Delete {
        /// Do not ask
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Args)]
pub struct ClientArgs {
    /// Only this tool; may be repeated [default: all that are installed]
    #[arg(long = "client", value_name = "NAME", value_enum)]
    clients: Vec<ClientArg>,
}

impl ClientArgs {
    /// Each one once; empty if none was named.
    pub fn clients(&self) -> Vec<AiClient> {
        AiClient::ALL
            .into_iter()
            .filter(|client| {
                self.clients
                    .iter()
                    .any(|arg| AiClient::from(*arg) == *client)
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ClientArg {
    ClaudeCode,
    Codex,
    #[value(alias = "agy")]
    Antigravity,
    Gemini,
}

impl From<ClientArg> for AiClient {
    fn from(client: ClientArg) -> Self {
        match client {
            ClientArg::ClaudeCode => Self::ClaudeCode,
            ClientArg::Codex => Self::Codex,
            ClientArg::Antigravity => Self::Antigravity,
            ClientArg::Gemini => Self::Gemini,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum NoteCommand {
    /// List notes, pinned first, then most recently edited
    List(ListArgs),
    /// Show one note
    Get {
        #[arg(help = ID_HELP)]
        id: String,
        /// Print only the Markdown body, verbatim (even with --json)
        #[arg(long)]
        body_only: bool,
    },
    /// Create a note
    ///
    /// Without --body, --body-file or --stdin, its body is the text that is
    /// piped in, if there is any.
    Create(CreateArgs),
    /// Change a note's title, body, category, color or pin
    Update(UpdateArgs),
    /// Append text to a note's body
    Append(AppendArgs),
    /// Delete a note (to the OS trash unless --permanent)
    Delete {
        #[arg(help = ID_HELP)]
        id: String,
        /// Delete for good instead of moving the file to the trash (requires full UUID)
        #[arg(long)]
        permanent: bool,
        #[arg(long, value_name = "TIME", value_parser = parse_time, help = IF_UNMODIFIED_HELP)]
        if_unmodified_since: Option<Timestamp>,
    },
    /// List a note's earlier texts, newest first, or print one of them
    ///
    /// Changing a note's body keeps the text it replaces. The 50 newest are
    /// kept, at most 4 MiB per note; deleting the note deletes them too.
    History {
        #[arg(help = ID_HELP)]
        id: String,
        #[arg(value_name = "VERSION", value_parser = parse_time, help = VERSION_HELP)]
        saved_at: Option<Timestamp>,
    },
    /// Bring back an earlier text of a note, keeping the one it replaces
    Restore {
        #[arg(help = ID_HELP)]
        id: String,
        #[arg(value_name = "VERSION", value_parser = parse_time, help = VERSION_HELP)]
        saved_at: Timestamp,
        #[arg(long, value_name = "TIME", value_parser = parse_time, help = IF_UNMODIFIED_HELP)]
        if_unmodified_since: Option<Timestamp>,
    },
    /// Find notes matching a search query
    Search {
        #[arg(help = SEARCH_HELP, allow_hyphen_values = true)]
        query: String,
        /// Only notes in this category
        #[arg(long, value_name = "NAME")]
        category: Option<String>,
        /// Show at most this many notes
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
    },
    /// Select the note in the running app and bring its window up
    Open {
        #[arg(help = ID_HELP)]
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct ListArgs {
    /// Only notes in this category
    #[arg(long, value_name = "NAME", conflicts_with = "uncategorized")]
    pub category: Option<String>,
    /// Only notes without a category
    #[arg(long)]
    pub uncategorized: bool,
    /// Only pinned notes
    #[arg(long)]
    pub pinned: bool,
    #[arg(long, help = color_help("Only notes of this color"))]
    pub color: Option<NoteColor>,
    /// Only notes shown as desktop tiles
    #[arg(long)]
    pub tile_open: bool,
    #[arg(long, value_name = "QUERY", allow_hyphen_values = true, help = SEARCH_HELP)]
    pub search: Option<String>,
    /// Show at most this many notes
    #[arg(long, value_name = "N")]
    pub limit: Option<usize>,
}

/// Where a new body comes from; at most one.
#[derive(Debug, Args)]
#[group(multiple = false)]
pub struct BodySource {
    /// Markdown body
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    pub body: Option<String>,
    /// Read the Markdown body from this UTF-8 file
    #[arg(long, value_name = "PATH")]
    pub body_file: Option<PathBuf>,
    /// Read the Markdown body from standard input
    #[arg(long)]
    pub stdin: bool,
}

impl BodySource {
    pub const fn is_given(&self) -> bool {
        self.body.is_some() || self.body_file.is_some() || self.stdin
    }
}

#[derive(Debug, Args)]
pub struct CreateArgs {
    /// Title (else the body's first heading or line)
    #[arg(long, allow_hyphen_values = true)]
    pub title: Option<String>,
    #[command(flatten)]
    pub body: BodySource,
    /// File under this category, creating it if needed
    #[arg(long, value_name = "NAME")]
    pub category: Option<String>,
    #[arg(long, help = color_help("Note color [default: the app's default color]"))]
    pub color: Option<NoteColor>,
    /// Pin the note to the top of the list
    #[arg(long)]
    pub pinned: bool,
    /// Also show the note as a desktop tile
    #[arg(long)]
    pub open_tile: bool,
}

#[derive(Debug, Args)]
pub struct UpdateArgs {
    #[arg(help = ID_HELP)]
    pub id: String,
    /// New title
    #[arg(long, conflicts_with = "clear_title", allow_hyphen_values = true)]
    pub title: Option<String>,
    /// Remove the title, so the body's first heading or line is used
    #[arg(long)]
    pub clear_title: bool,
    #[command(flatten)]
    pub body: BodySource,
    /// Move to this category, creating it if needed ("" for none)
    #[arg(long, value_name = "NAME")]
    pub category: Option<String>,
    #[arg(long, help = color_help("New color"))]
    pub color: Option<NoteColor>,
    /// Pin the note to the top of the list
    #[arg(long, conflicts_with = "unpin")]
    pub pin: bool,
    /// Unpin the note
    #[arg(long)]
    pub unpin: bool,
    #[arg(long, value_name = "TIME", value_parser = parse_time, help = IF_UNMODIFIED_HELP)]
    pub if_unmodified_since: Option<Timestamp>,
}

#[derive(Debug, Args)]
pub struct AppendArgs {
    #[arg(help = ID_HELP)]
    pub id: String,
    /// Text to append
    #[arg(
        required_unless_present = "stdin",
        conflicts_with = "stdin",
        allow_hyphen_values = true
    )]
    pub text: Option<String>,
    /// Read the text to append from standard input
    #[arg(long)]
    pub stdin: bool,
    /// Put between the body and the text unless the body already ends
    /// with it; \n, \t, \r and \\ are unescaped
    #[arg(
        long,
        value_name = "TEXT",
        default_value = "\\n",
        allow_hyphen_values = true
    )]
    pub separator: String,
    #[arg(long, value_name = "TIME", value_parser = parse_time, help = IF_UNMODIFIED_HELP)]
    pub if_unmodified_since: Option<Timestamp>,
}

#[derive(Debug, Subcommand)]
pub enum TaskCommand {
    /// List the note's task checkboxes in document order
    List {
        #[arg(help = ID_HELP)]
        id: String,
    },
    /// Tick or untick one task checkbox
    Toggle {
        #[arg(help = ID_HELP)]
        id: String,
        /// Task number, counted from 0 in document order (see `task list`)
        index: usize,
        #[arg(long, value_name = "TIME", value_parser = parse_time, help = IF_UNMODIFIED_HELP)]
        if_unmodified_since: Option<Timestamp>,
    },
}

#[derive(Debug, Subcommand)]
pub enum CategoryCommand {
    /// List categories with their note counts
    List,
    /// Create an empty category
    Create { name: String },
    /// Rename a category, moving its notes along
    Rename { old: String, new: String },
    /// Delete a category; its notes become uncategorized
    Delete { name: String },
}

#[derive(Debug, Subcommand)]
pub enum TileCommand {
    /// List the notes shown as desktop tiles
    List,
    /// Show the note as a desktop tile (in the running app, or at its next start), with
    /// those that its window was closed with
    Open {
        #[arg(help = ID_HELP)]
        id: String,
        /// Where the tile sits among other windows
        #[arg(long, value_enum)]
        layer: Option<Layer>,
    },
    /// Close the note's desktop tile; others in the same window stay
    Close {
        #[arg(help = ID_HELP)]
        id: String,
    },
    /// List the tiles that share a window
    Groups,
    /// Show notes in one window: that of the first one, with the others after it
    Group {
        #[arg(required = true, num_args = 2.., value_name = "ID", help = ID_HELP)]
        ids: Vec<String>,
        /// How they share it (a new window: stack; one that is shared already: as it is)
        #[arg(long, value_enum)]
        layout: Option<Layout>,
    },
    /// Give the note a window of its own again
    Ungroup {
        #[arg(help = ID_HELP)]
        id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum LinkCommand {
    /// List the notes linked with this one, in either direction and also in
    /// the text
    List {
        #[arg(help = ID_HELP)]
        id: String,
    },
    /// Link the note to TARGET, or change the label of that link
    Add {
        #[arg(help = ID_HELP)]
        id: String,
        #[arg(help = TARGET_HELP)]
        target: String,
        /// What the link means, such as "next": one line of at most 32
        /// characters ("" removes the label)
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        label: Option<String>,
    },
    /// Remove the link from the note to TARGET, but not one from TARGET to it
    Remove {
        #[arg(help = ID_HELP)]
        id: String,
        #[arg(help = TARGET_HELP)]
        target: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum BoardCommand {
    /// List the boards, the one that was shown last first
    List,
    /// Write a board as a JSON Canvas file, for Obsidian and others
    ///
    /// Makes a new folder in FOLDER, named like the board, with that file and
    /// the Markdown files and images of its notes.
    Export {
        #[arg(help = BOARD_HELP)]
        board: String,
        folder: PathBuf,
    },
    /// Make a board of a JSON Canvas file
    ///
    /// The texts and the Markdown files in it become notes, unless they are
    /// there already, and the lines become links.
    Import {
        file: PathBuf,
        /// Category for the new notes
        #[arg(long, value_name = "NAME")]
        category: Option<String>,
    },
}

/// How notes share the window of a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Layout {
    /// Below each other
    Stack,
    /// One at a time, with a tab for each
    Tabs,
}

impl From<Layout> for GroupLayout {
    fn from(layout: Layout) -> Self {
        match layout {
            Layout::Stack => Self::Stack,
            Layout::Tabs => Self::Tabs,
        }
    }
}

/// Where a tile sits in the window stack, as the app's tile toolbar sets
/// it: stored as two note fields, `kind` (desktop) and `always_on_top`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layer {
    /// An ordinary window
    Normal,
    /// Floats above other windows
    #[value(alias = "always_on_top")]
    AlwaysOnTop,
    /// Pinned to the desktop, below other windows
    Desktop,
}

impl Layer {
    pub fn of(kind: NoteKind, always_on_top: bool) -> Self {
        match (kind, always_on_top) {
            (NoteKind::Tile, _) => Self::Desktop,
            (NoteKind::Sticky, true) => Self::AlwaysOnTop,
            (NoteKind::Sticky, false) => Self::Normal,
        }
    }

    /// The note fields encoding this layer: `(kind, always_on_top)`.
    pub const fn note_fields(self) -> (NoteKind, bool) {
        match self {
            Self::Normal => (NoteKind::Sticky, false),
            Self::AlwaysOnTop => (NoteKind::Sticky, true),
            Self::Desktop => (NoteKind::Tile, false),
        }
    }
}

fn parse_time(raw: &str) -> Result<Timestamp, String> {
    raw.trim()
        .parse()
        .map_err(|error| format!("expected an RFC 3339 time such as 2026-01-31T09:30:00Z: {error}"))
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use clap::CommandFactory as _;

    use super::*;

    #[test]
    fn the_grammar_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn layers_round_trip_through_note_fields() {
        for layer in [Layer::Normal, Layer::AlwaysOnTop, Layer::Desktop] {
            let (kind, on_top) = layer.note_fields();
            assert_eq!(Layer::of(kind, on_top), layer);
        }
        // A desktop tile never floats; the app treats the pair the same way.
        assert_eq!(Layer::of(NoteKind::Tile, true), Layer::Desktop);
    }

    #[test]
    fn colors_are_names_or_codes() {
        let color = |text: &str| {
            Cli::try_parse_from(["floret-cli", "note", "list", "--color", text])
                .map(|cli| match cli.command {
                    Command::Note(NoteCommand::List(args)) => args.color,
                    other => panic!("{other:?}"),
                })
                .map_err(|error| error.to_string())
        };
        for preset in NoteColor::PRESETS {
            assert_eq!(color(&preset.to_string()), Ok(Some(preset)));
        }
        let own = "#7c3aed".parse().expect("a color");
        assert_eq!(color("#7c3aed"), Ok(Some(own)));
        assert_eq!(color("7C3AED"), Ok(Some(own)));
        let error = color("plaid").expect_err("not a color");
        assert!(error.contains("teal"), "{error}");
    }

    #[test]
    fn clients_are_named_by_their_ids() {
        for arg in ClientArg::value_variants() {
            let value = arg.to_possible_value().expect("not skipped");
            assert_eq!(value.get_name(), AiClient::from(*arg).id());
        }
        assert_eq!(ClientArg::value_variants().len(), AiClient::ALL.len());

        let argv = "floret-cli setup mcp add --client gemini --client codex --client gemini";
        let cli = Cli::try_parse_from(argv.split(' ')).expect("parses");
        assert_matches!(
            cli.command,
            Command::Setup(SetupCommand::Mcp(McpSetup::Add(args)))
                if args.clients() == [AiClient::Codex, AiClient::Gemini]
        );
    }

    #[test]
    fn times_parse_as_rfc3339_in_any_offset() {
        let utc = parse_time("2026-01-31T09:30:00Z").expect("utc");
        let offset = parse_time("2026-01-31T17:30:00+08:00").expect("offset");
        assert_eq!(utc, offset);
        parse_time("yesterday").unwrap_err();
    }

    #[test]
    fn global_options_may_follow_the_subcommand() {
        let cli = Cli::try_parse_from(["floret-cli", "note", "list", "--json", "--no-notify"])
            .expect("parses");
        assert!(cli.json && cli.no_notify);
    }

    #[test]
    fn markdown_lists_starting_with_hyphens_parse_as_values() {
        let create = Cli::try_parse_from([
            "floret-cli",
            "note",
            "create",
            "--body",
            "- [ ] buy milk\n- [x] call mom",
        ])
        .expect("create with markdown list");
        assert_matches!(
            create.command,
            Command::Note(NoteCommand::Create(args))
                if args.body.body.as_deref() == Some("- [ ] buy milk\n- [x] call mom")
        );

        let append = Cli::try_parse_from([
            "floret-cli",
            "note",
            "append",
            "0193abcd",
            "- [ ] follow up",
            "--separator",
            "\n---\n",
        ])
        .expect("append markdown task");
        assert_matches!(
            append.command,
            Command::Note(NoteCommand::Append(args))
                if args.text.as_deref() == Some("- [ ] follow up") && args.separator == "\n---\n"
        );

        let append_stdin =
            Cli::try_parse_from(["floret-cli", "note", "append", "0193abcd", "--stdin"])
                .expect("append --stdin still works");
        assert_matches!(
            append_stdin.command,
            Command::Note(NoteCommand::Append(args)) if args.stdin && args.text.is_none()
        );
    }

    #[test]
    fn mcp_subcommand_parses_read_only_and_global_flags() {
        let rw = Cli::try_parse_from(["floret-cli", "--data-dir", "/tmp/d", "--no-notify", "mcp"])
            .expect("mcp rw");
        assert!(rw.no_notify);
        assert_eq!(rw.data_dir, Some(PathBuf::from("/tmp/d")));
        assert_matches!(rw.command, Command::Mcp { read_only: false });

        let ro = Cli::try_parse_from(["floret-cli", "mcp", "--read-only", "--no-notify"])
            .expect("mcp ro");
        assert!(ro.no_notify);
        assert_matches!(ro.command, Command::Mcp { read_only: true });
    }
}
