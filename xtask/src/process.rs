//! Running other programs.

use std::process::Command;

use anyhow::Context as _;

/// Runs `command` with our output and fails if it does.
pub fn run(command: &mut Command) -> anyhow::Result<()> {
    let name = name(command);
    let status = command
        .status()
        .with_context(|| format!("could not start {name}"))?;
    status.exit_ok().with_context(|| format!("{name} failed"))
}

/// Runs `command` and returns what it prints.
pub fn output(command: &mut Command) -> anyhow::Result<String> {
    let name = name(command);
    let output = command
        .output()
        .with_context(|| format!("could not start {name}"))?;
    output.status.exit_ok().with_context(|| {
        let errors = String::from_utf8_lossy(&output.stderr);
        format!("{name} failed: {}", errors.trim())
    })?;
    Ok(String::from_utf8_lossy_owned(output.stdout))
}

/// Whether `command` starts and succeeds; its output is dropped.
pub fn succeeds(command: &mut Command) -> bool {
    command.output().is_ok_and(|output| output.status.success())
}

fn name(command: &Command) -> String {
    command.get_program().to_string_lossy().into_owned()
}
