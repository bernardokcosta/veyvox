use dioxus::prelude::*;

use super::{person_gradient, picture_address};

/// How much darker the end of a chosen colour is than its beginning.
const DARKER: u8 = 40;

type Rgb = (u8, u8, u8);

/// What is behind the profile of somebody: their picture, or colours in its place.
#[component]
pub(crate) fn Banner(
    picture: Option<String>,
    /// Whose it is, from which the colours follow if nothing else says them.
    id: String,
    /// The colour of their profile.
    accent: Option<String>,
    /// The colours they chose for their name.
    color: Option<String>,
    /// How strong the colours are.
    #[props(default = 0.6)]
    strength: f32,
    #[props(default)] class: String,
) -> Element {
    if let Some(picture) = picture {
        return rsx! {
            img { class: "object-cover {class}", src: picture_address(&picture), alt: "" }
        };
    }
    let (from, to) = colors(&id, accent.as_deref(), color.as_deref());
    rsx! {
        div {
            class,
            style: "background:linear-gradient(135deg, {css(from, strength)}, {css(to, strength)})",
        }
    }
}

fn colors(id: &str, accent: Option<&str>, color: Option<&str>) -> (Rgb, Rgb) {
    if let Some(accent) = accent.and_then(read) {
        let darker = |part: u8| part.saturating_sub(DARKER);
        let (red, green, blue) = accent;
        return (accent, (darker(red), darker(green), darker(blue)));
    }
    let gradient = person_gradient(id, color);
    let part = |text| read(text).unwrap_or_default();
    (part(gradient.from), part(gradient.to))
}

/// A colour such as `#7c6cf6`.
fn read(text: &str) -> Option<Rgb> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let part = |from: usize| u8::from_str_radix(digits.get(from..from + 2)?, 16).ok();
    Some((part(0)?, part(2)?, part(4)?))
}

fn css((red, green, blue): Rgb, strength: f32) -> String {
    format!("rgba({red}, {green}, {blue}, {strength})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_colour_becomes_darker_and_never_less_than_black() {
        assert_eq!(
            colors("1", Some("#7c1ef6"), Some("mint")),
            ((0x7c, 0x1e, 0xf6), (0x54, 0, 0xce))
        );
    }

    #[test]
    fn without_one_the_colours_are_those_of_the_name() {
        let mint = ((0x05, 0x96, 0x69), (0x10, 0xb9, 0x81));
        assert_eq!(colors("1", None, Some("mint")), mint);
        assert_eq!(colors("1", Some("red"), Some("mint")), mint);
        assert_eq!(colors("1", Some("#ééé"), Some("mint")), mint);
    }
}
