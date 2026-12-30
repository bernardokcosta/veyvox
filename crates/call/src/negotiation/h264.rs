//! What two ends can do with H.264 together: RFC 6184, 8.2.2.

use super::rtp::{Settings, text_of};

const LEVEL_SETTING: &str = "profile-level-id";
const ASYMMETRY_SETTING: &str = "level-asymmetry-allowed";
const MODE_SETTING: &str = "packetization-mode";
/// What it means when nobody says anything, as WebRTC takes it.
const DEFAULT_LEVEL: &str = "42e01f";

/// Which tools a picture is made with. The names are those of the standard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Profile {
    ConstrainedBaseline,
    Baseline,
    Main,
    ConstrainedHigh,
    High,
}

/// The number of a profile, the bits of its second byte that count, and what they are.
const PROFILES: [(u8, u8, u8, Profile); 8] = [
    (0x42, 0x4f, 0x40, Profile::ConstrainedBaseline),
    (0x4d, 0x8f, 0x80, Profile::ConstrainedBaseline),
    (0x58, 0xcf, 0xc0, Profile::ConstrainedBaseline),
    (0x42, 0x4f, 0x00, Profile::Baseline),
    (0x58, 0xcf, 0x80, Profile::Baseline),
    (0x4d, 0xaf, 0x00, Profile::Main),
    (0x64, 0xff, 0x0c, Profile::ConstrainedHigh),
    (0x64, 0xff, 0x00, Profile::High),
];

/// A profile and how large and fast its pictures may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Id {
    profile: Profile,
    flags: u8,
    number: u8,
    level: u8,
}

impl Id {
    fn read(settings: &Settings) -> Option<Self> {
        let text = settings
            .get(LEVEL_SETTING)
            .map_or_else(|| DEFAULT_LEVEL.to_owned(), text_of);
        if text.len() != DEFAULT_LEVEL.len() {
            return None;
        }

        let all = u32::from_str_radix(&text, 16).ok()?;
        let [_, number, flags, level] = all.to_be_bytes();
        let (.., profile) = PROFILES
            .iter()
            .find(|(of, mask, bits, _)| *of == number && flags & mask == *bits)?;
        Some(Self {
            profile: *profile,
            flags,
            number,
            level,
        })
    }
}

fn mode(settings: &Settings) -> String {
    settings
        .get(MODE_SETTING)
        .map_or_else(|| "0".to_owned(), text_of)
}

fn is_asymmetric(settings: &Settings) -> bool {
    settings
        .get(ASYMMETRY_SETTING)
        .is_some_and(|value| text_of(value) == "1")
}

/// Whether what one end makes can be read by the other.
pub(super) fn is_same(own: &Settings, other: &Settings) -> bool {
    let (Some(first), Some(second)) = (Id::read(own), Id::read(other)) else {
        return false;
    };
    first.profile == second.profile && mode(own) == mode(other)
}

/// The profile and level both ends use then.
pub(super) fn agreed_level(own: &Settings, other: &Settings) -> Option<String> {
    let (first, second) = (Id::read(own)?, Id::read(other)?);
    let level = if is_asymmetric(own) && is_asymmetric(other) {
        first.level
    } else {
        first.level.min(second.level)
    };
    Some(format!(
        "{:02x}{:02x}{level:02x}",
        first.number, first.flags
    ))
}

/// Whether it is the profile that needs the fewest bits.
pub(super) fn is_high(settings: &Settings) -> bool {
    Id::read(settings).is_some_and(|id| id.profile == Profile::High)
}

/// Writes down what was agreed on.
pub(super) fn set_level(settings: &mut Settings, level: &str) {
    settings.insert(LEVEL_SETTING.to_owned(), level.into());
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    fn settings(level: &str, is_asymmetric: bool) -> Settings {
        Settings::from([
            (LEVEL_SETTING.to_owned(), json!(level)),
            (MODE_SETTING.to_owned(), json!(1)),
            (ASYMMETRY_SETTING.to_owned(), json!(u8::from(is_asymmetric))),
        ])
    }

    #[rstest]
    #[case::the_same("42e01f", "42e01f", true)]
    #[case::another_level("42e01f", "42e034", true)]
    #[case::written_in_another_way("42e01f", "42c01f", true)]
    #[case::baseline_is_not_constrained("42e01f", "42001f", false)]
    #[case::high("640032", "64001f", true)]
    #[case::high_is_not_constrained_high("640032", "640c1f", false)]
    #[case::high_is_not_baseline("640032", "42e01f", false)]
    #[case::nonsense("640032", "zz", false)]
    fn profiles_match(#[case] own: &str, #[case] other: &str, #[case] is_same_one: bool) {
        assert_eq!(
            is_same(&settings(own, true), &settings(other, true)),
            is_same_one
        );
    }

    #[test]
    fn each_end_keeps_its_level_when_both_allow_it() {
        let level = agreed_level(&settings("64001f", true), &settings("640032", true));

        assert_eq!(level.as_deref(), Some("64001f"));
    }

    #[test]
    fn otherwise_the_lower_level_counts() {
        let level = agreed_level(&settings("640032", true), &settings("64001f", false));

        assert_eq!(level.as_deref(), Some("64001f"));
    }
}
