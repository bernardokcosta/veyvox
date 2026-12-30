/// `name`, with a number if a role is called that already. Small and large letters are the
/// same.
pub(super) fn unused_name(name: &str, used: &[String]) -> String {
    let is_used = |name: &str| used.iter().any(|used| is_same(used, name));
    let numbered = (2_u32..).map(|number| format!("{name} {number}"));
    let mut names = std::iter::once(name.to_owned()).chain(numbered);
    names.find(|name| !is_used(name)).unwrap_or_default()
}

pub(super) fn is_same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(&[], "Team")]
    #[case(&["Crew"], "Team")]
    #[case(&["team"], "Team 2")]
    #[case(&["Team", "TEAM 2", "Team 4"], "Team 3")]
    fn a_new_role_has_a_name_of_its_own(#[case] used: &[&str], #[case] expected: &str) {
        let used: Vec<_> = used.iter().map(|&name| name.to_owned()).collect();
        assert_eq!(unused_name("Team", &used), expected);
    }
}
