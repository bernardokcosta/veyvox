//! Runs the programs that make packages.

use std::{
    io::{self, Read},
    process::{Command, Stdio},
    thread,
    time::Duration,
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

/// Runs a program that something else on the computer can get in the way of: again after a
/// pause, `tries` times at most.
///
/// # Errors
///
/// If it says each time that it failed.
pub(crate) fn run_again(command: &mut Command, tries: u32, pause: Duration) -> Result<()> {
    for _ in 1..tries {
        let Err(why) = run(command) else {
            return Ok(());
        };
        eprintln!("{why}; trying again");
        thread::sleep(pause);
    }
    run(command)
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

    /// Fails as often as there are letters missing in the file it writes to.
    fn third_time_lucky(file: &std::path::Path) -> Command {
        let mut sh = Command::new("sh");
        sh.args(["-c", "printf x >> \"$0\"; test \"$(cat \"$0\")\" = xxx"])
            .arg(file);
        sh
    }

    #[test]
    fn a_program_that_fails_is_tried_again_and_not_for_ever() {
        let folder = tempfile::tempdir().unwrap();
        let mut enough = third_time_lucky(&folder.path().join("enough"));
        let mut too_few = third_time_lucky(&folder.path().join("too-few"));

        assert!(run_again(&mut enough, 3, Duration::ZERO).is_ok());
        assert!(run_again(&mut too_few, 2, Duration::ZERO).is_err());
    }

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
