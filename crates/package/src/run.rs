//! Runs the programs that make packages.

use std::process::{Command, Stdio};

use anyhow::{Context as _, Result, bail};

/// Runs a program and waits for it.
///
/// # Errors
///
/// If it is missing or says that it failed.
pub(crate) fn run(command: &mut Command) -> Result<()> {
    let name = command.get_program().to_string_lossy().into_owned();
    let status = command
        .status()
        .with_context(|| format!("cannot run {name}"))?;
    if !status.success() {
        bail!("{name} failed: {status}");
    }
    Ok(())
}

/// Runs a program and gives back what it writes.
///
/// # Errors
///
/// If it is missing, says that it failed, or writes something else than text.
pub(crate) fn output(command: &mut Command) -> Result<String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let output = command
        .stderr(Stdio::inherit())
        .output()
        .with_context(|| format!("cannot run {name}"))?;
    if !output.status.success() {
        bail!("{name} failed: {}", output.status);
    }
    Ok(String::from_utf8(output.stdout)?)
}
