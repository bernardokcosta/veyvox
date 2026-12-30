//! How a browser is told what it decodes.

use std::fmt::Write as _;

use mp4_atom::{Atom, Av1c, Codec, Encode as _, Hvcc};

use crate::Track;

/// How many bytes are before what is in a part of a file.
const HEAD: usize = 8;

/// What a decoder of a browser has to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// How the pictures are encoded, as RFC 6381 writes it.
    pub codec: String,
    /// What is said once for all of them.
    pub description: Vec<u8>,
    /// How large they are.
    pub size: (u32, u32),
}

impl Track {
    /// For the decoder of a browser. `None` if hardly any browser knows it.
    #[must_use]
    pub fn config(&self) -> Option<Config> {
        let (codec, description) = match &self.codec {
            Codec::Avc1(it) => {
                let own = &it.avcc;
                let numbers = [
                    own.avc_profile_indication,
                    own.profile_compatibility,
                    own.avc_level_indication,
                ];
                (format!("avc1.{}", hex(&numbers)), body(own)?)
            }
            Codec::Hvc1(it) => (hevc("hvc1", &it.hvcc), body(&it.hvcc)?),
            Codec::Hev1(it) => (hevc("hev1", &it.hvcc), body(&it.hvcc)?),
            Codec::Av01(it) => (av1(&it.av1c), body(&it.av1c)?),
            _ => return None,
        };
        let visual = self.codec.visual()?;
        Some(Config {
            codec,
            description,
            size: (visual.width.into(), visual.height.into()),
        })
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        // A text has always room.
        let _ = write!(text, "{byte:02x}");
        text
    })
}

fn body(part: &impl Atom) -> Option<Vec<u8>> {
    let mut whole = Vec::new();
    part.encode(&mut whole).ok()?;
    whole.get(HEAD..).map(<[u8]>::to_vec)
}

/// As ISO/IEC 14496-15 says in annex E.
fn hevc(name: &str, own: &Hvcc) -> String {
    const SPACES: [&str; 4] = ["", "A", "B", "C"];
    let space = SPACES[usize::from(own.general_profile_space & 3)];
    let kinds = u32::from_be_bytes(own.general_profile_compatibility_flags).reverse_bits();
    let tier = if own.general_tier_flag { "H" } else { "L" };
    let mut text = format!(
        "{name}.{space}{}.{kinds:X}.{tier}{}",
        own.general_profile_idc, own.general_level_idc
    );
    let limits = &own.general_constraint_indicator_flags;
    let said = limits
        .iter()
        .rposition(|byte| *byte != 0)
        .map_or(0, |at| at + 1);
    for byte in &limits[..said] {
        let _ = write!(text, ".{byte:X}");
    }
    text
}

fn av1(own: &Av1c) -> String {
    let tier = if own.seq_tier_0 { "H" } else { "M" };
    let bits = match (own.high_bitdepth, own.twelve_bit) {
        (false, _) => 8,
        (true, false) => 10,
        (true, true) => 12,
    };
    format!(
        "av01.{}.{:02}{tier}.{bits:02}",
        own.seq_profile, own.seq_level_idx_0
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hevc_is_called_as_phones_make_it() {
        let own = Hvcc {
            general_profile_idc: 1,
            general_profile_compatibility_flags: [0x60, 0, 0, 0],
            general_constraint_indicator_flags: [0xb0, 0, 0, 0, 0, 0],
            general_level_idc: 120,
            ..Hvcc::new()
        };
        assert_eq!(hevc("hvc1", &own), "hvc1.1.6.L120.B0");
    }

    #[test]
    fn av1_is_called_as_browsers_do() {
        let own = Av1c {
            seq_level_idx_0: 4,
            ..Default::default()
        };
        assert_eq!(av1(&own), "av01.0.04M.08");
    }
}
