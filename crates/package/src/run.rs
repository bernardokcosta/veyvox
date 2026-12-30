//! Runs the programs that make packages.

use std::{
    io::{self, Read},
    process::{Command, Stdio},
};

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

/// Runs a program that reads all of `from`, and waits for it.
///
/// # Errors
///
/// If it is missing, says that it failed, or `from` cannot be read.
pub(crate) fn feed(command: &mut Command, mut from: impl Read) -> Result<()> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::piped())
        .spawn()
        .with_context(|| format!("cannot run {name}"))?;
    // It ends when nothing more can come, so this side has to be gone before it is waited for.
    let fed = child
        .stdin
        .take()
        .map_or(Ok(0), |mut stdin| io::copy(&mut from, &mut stdin));
    let status = child.wait()?;
    if !status.success() {
        bail!("{name} failed: {status}");
    }
    match fed {
        // It had enough before the end.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        fed => fed
            .map(drop)
            .with_context(|| format!("cannot give {name} what it reads")),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_reads_everything_it_is_fed() {
        let mut sort = Command::new("sort");
        sort.stdout(Stdio::null());
        feed(&mut sort, &b"b\na\n"[..]).unwrap();
    }

    #[test]
    fn what_cannot_be_read_is_an_error() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::InvalidData.into())
            }
        }
        let mut sort = Command::new("sort");
        sort.stdout(Stdio::null());
        assert!(feed(&mut sort, Broken).is_err());
    }
}
