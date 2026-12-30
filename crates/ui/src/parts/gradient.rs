//! The colours of whatever has no picture. See `docs/systems/design-system.md`.

/// Two colours, and the one that shines around them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Gradient {
    pub(crate) from: &'static str,
    pub(crate) to: &'static str,
    pub(crate) glow: &'static str,
}

/// By the name under which the server keeps them.
type Palette = [(&'static str, Gradient); 7];

/// The colours somebody can choose for themselves.
pub(crate) const PEOPLE: Palette = [
    ("mint", gradient("#059669", "#10b981", "#10b981")),
    ("sky", gradient("#3b82f6", "#6366f1", "#6366f1")),
    ("lavender", gradient("#a78bfa", "#c084fc", "#c084fc")),
    ("coral", gradient("#f97316", "#ef4444", "#f97316")),
    ("rose", gradient("#f43f5e", "#ec4899", "#ec4899")),
    ("teal", gradient("#14b8a6", "#06b6d4", "#06b6d4")),
    ("amber", gradient("#f59e0b", "#eab308", "#f59e0b")),
];

const SPACES: Palette = [
    ("coral", gradient("#ef4444", "#f97316", "#f97316")),
    ("rose", gradient("#ec4899", "#f472b6", "#ec4899")),
    ("teal", gradient("#14b8a6", "#06b6d4", "#06b6d4")),
    ("amber", gradient("#f59e0b", "#eab308", "#f59e0b")),
    ("sky", gradient("#3b82f6", "#6366f1", "#6366f1")),
    ("lavender", gradient("#a78bfa", "#c084fc", "#c084fc")),
    ("mint", gradient("#059669", "#10b981", "#10b981")),
];

const fn gradient(from: &'static str, to: &'static str, glow: &'static str) -> Gradient {
    Gradient { from, to, glow }
}

impl Gradient {
    /// As a background.
    pub(crate) fn css(self) -> String {
        format!("linear-gradient(135deg, {}, {})", self.from, self.to)
    }
}

/// The colours of somebody: those they chose, or some that always are theirs.
pub(crate) fn person_gradient(id: &str, chosen: Option<&str>) -> Gradient {
    pick(&PEOPLE, id, chosen)
}

/// The same for a space.
pub(crate) fn space_gradient(id: &str, chosen: Option<&str>) -> Gradient {
    pick(&SPACES, id, chosen)
}

fn pick(palette: &Palette, id: &str, chosen: Option<&str>) -> Gradient {
    let by_name = palette
        .iter()
        .find(|(name, _)| chosen == Some(*name))
        .map(|(_, gradient)| *gradient);
    by_name.unwrap_or_else(|| {
        let index = usize::try_from(hash(id)).unwrap_or_default() % palette.len();
        palette[index].1
    })
}

/// djb2, as in the web client: everybody has the same colour everywhere.
fn hash(text: &str) -> u32 {
    text.encode_utf16().fold(5381, |hash: u32, unit| {
        hash.wrapping_mul(33).wrapping_add(u32::from(unit))
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    // What `getAvatarGradient` of the web client answers.
    #[rstest]
    #[case("1", "#f43f5e")]
    #[case("7203958203948203", "#a78bfa")]
    #[case("alice", "#f43f5e")]
    fn somebody_has_the_same_colours_as_in_the_web_client(#[case] id: &str, #[case] from: &str) {
        assert_eq!(person_gradient(id, None).from, from);
    }

    #[test]
    fn a_chosen_colour_comes_first() {
        assert_eq!(person_gradient("1", Some("mint")).from, "#059669");
        assert_eq!(space_gradient("1", Some("mint")).from, "#059669");
    }

    #[test]
    fn a_colour_this_client_does_not_know_is_none() {
        assert_eq!(
            person_gradient("1", Some("plaid")),
            person_gradient("1", None)
        );
    }
}
