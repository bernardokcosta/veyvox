//! Which program started which.

use crate::ProcessId;

/// More than any computer has. A process that is gone can leave a circle.
const DEEPEST: usize = 64;

/// Whether a process is another one or was started by it, directly or not.
pub(crate) fn is_within(
    process: ProcessId,
    tree: ProcessId,
    parent: impl Fn(ProcessId) -> Option<ProcessId>,
) -> bool {
    std::iter::successors(Some(process), |process| parent(*process))
        .take(DEEPEST)
        .any(|process| process == tree)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::itself(10, true)]
    #[case::child(11, true)]
    #[case::grandchild(12, true)]
    #[case::parent(1, false)]
    #[case::another(20, false)]
    #[case::circle(30, false)]
    fn a_tree_is_a_program_and_all_it_started(#[case] process: u32, #[case] expected: bool) {
        let parents = [(10, 1), (11, 10), (12, 11), (20, 1), (30, 31), (31, 30)];
        let found = is_within(ProcessId(process), ProcessId(10), |of| {
            let known = parents.iter().find(|(process, _)| *process == of.0);
            known.map(|(_, parent)| ProcessId(*parent))
        });

        assert_eq!(found, expected);
    }
}
