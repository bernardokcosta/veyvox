//! Which program started which.

use std::fs;

use crate::ProcessId;

/// The program that started another one, if that still runs.
pub(super) fn parent(process: ProcessId) -> Option<ProcessId> {
    parent_in(&fs::read_to_string(format!("/proc/{}/stat", process.0)).ok()?)
}

/// Reads the parent out of a line like `42 (a name) S 7 …`. The name can have brackets.
fn parent_in(status: &str) -> Option<ProcessId> {
    let (_, rest) = status.rsplit_once(')')?;
    rest.split_whitespace().nth(1)?.parse().ok().map(ProcessId)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::simple("42 (veyvox) S 7 42 42 0", Some(7))]
    #[case::strange_name("42 (a) b (c) R 7 42 42 0", Some(7))]
    #[case::cut_off("42 (veyvox) S", None)]
    #[case::empty("", None)]
    fn the_parent_is_read(#[case] status: &str, #[case] expected: Option<u32>) {
        assert_eq!(parent_in(status), expected.map(ProcessId));
    }

    #[test]
    fn this_program_has_the_parent_it_says() {
        let expected = ProcessId(std::os::unix::process::parent_id());

        assert_eq!(parent(ProcessId::own()), Some(expected));
    }
}
