//! Versions as releases are called.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

/// `1.19.0`, or `1.19.0-beta-3`, which comes before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version {
    numbers: [u32; 3],
    stage: Stage,
}

/// In the order in which they come out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Stage {
    Beta(u32),
    Final,
}

/// It is not written like a version.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is no version")]
pub struct NoVersion(String);

impl Version {
    /// Whether it is one to try out, and not for everybody.
    #[must_use]
    pub const fn is_beta(self) -> bool {
        matches!(self.stage, Stage::Beta(_))
    }
}

impl FromStr for Version {
    type Err = NoVersion;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        parse(text).ok_or_else(|| NoVersion(text.to_owned()))
    }
}

fn parse(text: &str) -> Option<Version> {
    let (numbers, stage) = match text.split_once("-beta-") {
        Some((numbers, beta)) => (numbers, Stage::Beta(number(beta)?)),
        None => (text, Stage::Final),
    };
    let mut parts = numbers.split('.');
    let numbers = [
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
    ];
    parts.next().is_none().then_some(Version { numbers, stage })
}

/// Only digits: a sign or a zero in front would be another name for the same version.
fn number(text: &str) -> Option<u32> {
    let is_plain = text.bytes().all(|it| it.is_ascii_digit());
    let is_shortest = text == "0" || !text.starts_with('0');
    (is_plain && is_shortest).then(|| text.parse().ok())?
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.numbers;
        write!(f, "{major}.{minor}.{patch}")?;
        match self.stage {
            Stage::Beta(beta) => write!(f, "-beta-{beta}"),
            Stage::Final => Ok(()),
        }
    }
}

impl TryFrom<String> for Version {
    type Error = NoVersion;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn version(text: &str) -> Version {
        text.parse().unwrap()
    }

    #[test]
    fn versions_follow_each_other_by_number() {
        let in_order = [
            "1.9.0",
            "1.18.3",
            "1.19.0-beta-2",
            "1.19.0-beta-10",
            "1.19.0",
            "1.19.1-beta-1",
            "2.0.0",
        ];
        let mut sorted = in_order.map(version);
        sorted.sort_unstable();
        assert_eq!(sorted.map(|it| it.to_string()), in_order);
    }

    #[test]
    fn only_a_beta_is_one() {
        assert!(version("1.19.0-beta-3").is_beta());
        assert!(!version("1.19.0").is_beta());
    }

    #[rstest]
    #[case::nothing("")]
    #[case::a_tag("v1.19.0")]
    #[case::two_numbers("1.19")]
    #[case::four_numbers("1.19.0.1")]
    #[case::a_sign("1.+19.0")]
    #[case::a_zero_in_front("1.019.0")]
    #[case::another_word("1.19.0-rc-1")]
    #[case::a_beta_without_number("1.19.0-beta-")]
    #[case::too_large("1.19.99999999999")]
    fn anything_else_is_no_version(#[case] text: &str) {
        assert_eq!(text.parse::<Version>(), Err(NoVersion(text.to_owned())));
    }
}
