//! What makes a photo lighter before it leaves. The same as on a computer, see
//! `crates/images/src/photo.rs`.

/// Lighter ones go as they are, in bytes: the difference would not be worth it.
pub(crate) const HEAVY: f64 = 350.0 * 1024.0;
/// The longest side a photo keeps.
pub(crate) const SIDE: u32 = 2560;
/// How exact it stays, up to 1.
pub(crate) const QUALITY: f64 = 0.85;
/// It is only taken if it has at most such a part of the bytes.
pub(crate) const WORTH_IT: f64 = 0.9;

/// A kind of picture that is drawn again.
pub(crate) struct Kind {
    from: &'static str,
    /// What it is afterwards.
    pub(crate) becomes: &'static str,
    /// What such files are called, without a dot.
    pub(crate) extension: &'static str,
}

/// All of them. A photo stays one, and everything else keeps what is transparent.
pub(crate) const KINDS: [Kind; 3] = [
    Kind {
        from: "image/jpeg",
        becomes: "image/jpeg",
        extension: "jpg",
    },
    Kind {
        from: "image/png",
        becomes: "image/webp",
        extension: "webp",
    },
    Kind {
        from: "image/webp",
        becomes: "image/webp",
        extension: "webp",
    },
];

impl Kind {
    pub(crate) fn is(&self, name: &str) -> bool {
        name.eq_ignore_ascii_case(self.from)
    }
}

/// Whether a picture moves, from the first bytes of its file. Drawn again it would not.
pub(crate) fn moves(kind: &Kind, head: &[u8]) -> bool {
    match kind.from {
        "image/webp" => {
            let is_extended = head.get(12..16) == Some(b"VP8X");
            is_extended && head.get(20).is_some_and(|flags| flags & 0x02 != 0)
        }
        "image/png" => {
            // What says that it moves comes before the picture itself.
            let mut names = head.windows(4);
            names.find(|it| [b"acTL", b"IDAT"].contains(&(*it).as_array().unwrap_or(b"IDAT")))
                == Some(b"acTL")
        }
        _ => false,
    }
}

/// The size of a picture when no side may be longer than `side`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it only gets smaller"
)]
pub(crate) fn fitted((width, height): (u32, u32), side: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= side {
        return (width.max(1), height.max(1));
    }
    let scale = f64::from(side) / f64::from(longest);
    let less = |length: u32| ((f64::from(length) * scale).round() as u32).max(1);
    (less(width), less(height))
}

/// The name of a file that is of another kind now.
pub(crate) fn renamed(name: &str, extension: &str) -> String {
    let base = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    };
    format!("{base}.{extension}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(name: &str) -> &'static Kind {
        KINDS.iter().find(|kind| kind.is(name)).unwrap()
    }

    #[test]
    fn a_moving_picture_says_so_at_its_start() {
        let mut webp = *b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x02";
        assert!(moves(kind("image/webp"), &webp));
        webp[20] = 0x10;
        assert!(!moves(kind("image/webp"), &webp));

        assert!(moves(kind("image/png"), b"....IHDR....acTL....IDAT"));
        assert!(!moves(kind("image/png"), b"....IHDR....IDAT....acTL"));
        assert!(!moves(kind("image/jpeg"), b"acTL"));
    }

    #[test]
    fn a_large_picture_keeps_its_shape() {
        assert_eq!(fitted((5120, 2880), SIDE), (2560, 1440));
        assert_eq!(fitted((100, 9000), 300), (3, 300));
        assert_eq!(fitted((800, 600), SIDE), (800, 600));
        assert_eq!(fitted((9000, 1), 300), (300, 1));
    }

    #[test]
    fn a_file_is_called_by_what_it_is() {
        assert_eq!(renamed("photo.PNG", "webp"), "photo.webp");
        assert_eq!(renamed(".hidden", "webp"), ".hidden.webp");
        assert_eq!(renamed("photo", "jpg"), "photo.jpg");
    }
}
