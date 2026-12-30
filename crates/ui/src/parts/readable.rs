//! Colours of names that can be read.
//!
//! People choose them in front of a dark screen, so most are pastels that vanish on white.
//! With light colours a name keeps its hue and is darkened just until it can be read.

/// WCAG AA for text of any size.
const CONTRAST: f64 = 4.5;
/// Of the darkest surface a name is on, with light colours.
const SURFACE: f64 = 0.76;
/// How much is left of every channel in one step.
const STEP: f64 = 0.94;

/// `color` as text. Anything but `#rrggbb` stays as it is.
pub(crate) fn readable(color: &str, is_light: bool) -> String {
    let Some(mut channels) = channels(color).filter(|_| is_light) else {
        return color.to_owned();
    };
    while (SURFACE + 0.05) / (luminance(channels) + 0.05) < CONTRAST {
        channels = channels.map(|channel| (channel * STEP).floor());
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "channels lie between 0 and 255"
    )]
    let [red, green, blue] = channels.map(|channel| channel as u8);
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// `color` at a tenth of its strength, for what is behind it.
pub(crate) fn tint(color: &str) -> String {
    if channels(color).is_some() {
        format!("{color}1a")
    } else {
        format!("color-mix(in srgb, {color} 10%, transparent)")
    }
}

fn channels(color: &str) -> Option<[f64; 3]> {
    let digits = color.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [_, red, green, blue] = value.to_be_bytes();
    Some([red, green, blue].map(f64::from))
}

fn luminance(channels: [f64; 3]) -> f64 {
    let [red, green, blue] = channels.map(|channel| {
        let value = channel / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126f64.mul_add(red, 0.7152f64.mul_add(green, 0.0722 * blue))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pale_name_is_darkened_only_on_white() {
        assert_eq!(readable("#ffee99", false), "#ffee99");
        let dark = readable("#ffee99", true);
        assert!(luminance(channels(&dark).unwrap()) < 0.14, "{dark}");
        assert_eq!(readable("#000080", true), "#000080");
        assert_eq!(
            readable("rgb(var(--accent-rose))", true),
            "rgb(var(--accent-rose))"
        );
    }

    #[test]
    fn what_is_behind_a_name_has_its_colour() {
        assert_eq!(tint("#7c6cf6"), "#7c6cf61a");
        assert_eq!(tint("red"), "color-mix(in srgb, red 10%, transparent)");
    }
}
