//! Which of two versions is the newer one.

/// A version such as `1.19.0` or `1.19.0-beta-4`, in the order they were released: what
/// has a name after its numbers comes before the release itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Version {
    numbers: [u64; 3],
    stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Before(Vec<Part>),
    Released,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Number(u64),
    Name(String),
}

impl Version {
    /// Nothing for a text that begins with fewer than three numbers.
    pub(super) fn read(text: &str) -> Option<Self> {
        let mut parts = text.trim().splitn(3, '.');
        let (major, minor, rest) = (parts.next()?, parts.next()?, parts.next()?);
        let digits = rest
            .find(|character: char| !character.is_ascii_digit())
            .unwrap_or(rest.len());
        let (patch, name) = rest.split_at(digits);

        // What a build adds after a plus says nothing about the order.
        let name = name.split('+').next().unwrap_or_default();
        Some(Self {
            numbers: [number(major)?, number(minor)?, number(patch)?],
            stage: name.strip_prefix('-').map_or(Stage::Released, |name| {
                Stage::Before(name.split(['-', '.']).map(Part::read).collect())
            }),
        })
    }

    /// Whether it is one for people who try what is not finished.
    pub(super) const fn is_early(&self) -> bool {
        matches!(self.stage, Stage::Before(_))
    }
}

impl Part {
    fn read(text: &str) -> Self {
        number(text).map_or_else(|| Self::Name(text.to_owned()), Self::Number)
    }
}

fn number(text: &str) -> Option<u64> {
    let is_number = text.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| text.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::Version;

    #[rstest]
    #[case("1.0.9", "1.0.10")]
    #[case("1.9.0", "1.10.0")]
    #[case::a_beta_and_its_release("1.5.0-beta-1", "1.5.0")]
    #[case::two_betas("1.5.0-beta-4", "1.5.0-beta-5")]
    #[case::ten_betas("1.5.0-beta-9", "1.5.0-beta-10")]
    #[case::with_a_point("1.5.0-rc.1", "1.5.0-rc.2")]
    #[case::a_release_and_the_next_beta("1.4.9", "1.5.0-beta-1")]
    fn the_second_is_newer(#[case] older: &str, #[case] newer: &str) {
        let (older, newer) = (Version::read(older), Version::read(newer));

        assert!(older.is_some());
        assert!(older < newer);
    }

    #[test]
    fn a_build_of_the_same_version_is_no_other_version() {
        assert_eq!(Version::read("1.5.0+7"), Version::read("1.5.0"));
    }

    #[rstest]
    #[case("nightly")]
    #[case("1.0")]
    #[case("1..0")]
    #[case("1.x.0")]
    #[case("")]
    fn what_has_no_three_numbers_is_no_version(#[case] text: &str) {
        assert_eq!(Version::read(text), None);
    }
}
