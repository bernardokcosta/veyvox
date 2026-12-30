//! Pictures on this computer that somebody makes stickers of.

use std::rc::Rc;

use veyvox_client::files::Outbound;
use veyvox_domain::stickers::STICKER_NAME_MAX;

use super::cut;
use crate::{
    host::{Host, Prepared, Wanted},
    texts::Texts,
};

const MEBIBYTE: u64 = 1024 * 1024;
const KINDS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

/// A picture that can be sent, with a small one of it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Chosen {
    pub(crate) file: Outbound,
    pub(crate) preview: String,
}

/// Why a file cannot become a sticker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unfit {
    /// There is nothing in it, or more than the server takes.
    Size,
    Kind,
    /// It says it is a picture, but is none.
    Broken,
}

impl Unfit {
    pub(crate) fn text(self, texts: Texts, max_mb: u64) -> String {
        match self {
            Self::Size => texts.fill("chat:stickers.invalidSize", &[("max", &max_mb)]),
            Self::Kind => texts.get("chat:stickers.invalidType"),
            Self::Broken => texts.get("chat:stickers.invalidImage"),
        }
    }
}

/// What can be said about a file without looking for it.
pub(crate) fn check(file: &Outbound) -> Result<(), Unfit> {
    let kind = file.name.rsplit_once('.').map(|(_, kind)| kind);
    let is_picture =
        kind.is_some_and(|kind| KINDS.iter().any(|known| kind.eq_ignore_ascii_case(known)));
    if is_picture { Ok(()) } else { Err(Unfit::Kind) }
}

/// What a sticker is called at first: like its file.
pub(crate) fn name_of(file_name: &str) -> String {
    let name = file_name
        .rsplit_once('.')
        .filter(|(_, kind)| !kind.is_empty())
        .map_or(file_name, |(name, _)| name);
    cut(name, STICKER_NAME_MAX).to_owned()
}

/// Looks at a file. It is sent as it is, so that it still moves.
pub(crate) async fn prepare(
    host: &Rc<dyn Host>,
    file: Outbound,
    max_mb: u64,
) -> Result<Chosen, Unfit> {
    check(&file)?;
    let prepared = host
        .prepare(file, false, Rc::new(|_| {}))
        .await
        .ok_or(Unfit::Broken)?;
    chosen(prepared, max_mb)
}

/// How large a file is, is only known now.
fn chosen(Prepared { file, preview }: Prepared, max_mb: u64) -> Result<Chosen, Unfit> {
    if file.size == 0 || file.size > max_mb * MEBIBYTE {
        return Err(Unfit::Size);
    }
    let preview = preview.ok_or(Unfit::Broken)?;
    Ok(Chosen { file, preview })
}

/// Lets somebody choose one picture. `None` if they did not.
pub(crate) async fn choose_one(host: Rc<dyn Host>, max_mb: u64) -> Option<Result<Chosen, Unfit>> {
    let file = host.choose_file(Wanted::Picture).await?;
    Some(prepare(&host, file, max_mb).await)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_client::files::Content;

    use super::*;

    fn file(name: &str, size: u64) -> Outbound {
        Outbound {
            name: name.to_owned(),
            size,
            content: Content::File(name.into()),
        }
    }

    #[rstest]
    #[case::small_letters("cat.png", Ok(()))]
    #[case::large_letters("cat.GIF", Ok(()))]
    #[case::another_kind("cat.svg", Err(Unfit::Kind))]
    #[case::no_kind("cat", Err(Unfit::Kind))]
    fn a_file_says_by_its_name_that_it_is_a_picture(
        #[case] name: &str,
        #[case] expected: Result<(), Unfit>,
    ) {
        assert_eq!(check(&file(name, 0)), expected);
    }

    #[rstest]
    #[case::smallest(1, true, None)]
    #[case::largest(2 * MEBIBYTE, true, None)]
    #[case::empty(0, false, Some(Unfit::Size))]
    #[case::too_large(2 * MEBIBYTE + 1, true, Some(Unfit::Size))]
    #[case::no_picture(1, false, Some(Unfit::Broken))]
    fn a_picture_has_a_size_the_server_takes(
        #[case] size: u64,
        #[case] is_picture: bool,
        #[case] expected: Option<Unfit>,
    ) {
        let prepared = Prepared {
            file: file("cat.png", size),
            preview: is_picture.then(|| "data:".to_owned()),
        };
        assert_eq!(chosen(prepared, 2).err(), expected);
    }

    #[rstest]
    #[case("cat.png", "cat")]
    #[case("my.cat.png", "my.cat")]
    #[case("cat", "cat")]
    #[case(".png", "")]
    fn a_sticker_is_called_like_its_file(#[case] file: &str, #[case] name: &str) {
        assert_eq!(name_of(file), name);
    }

    #[test]
    fn a_long_name_of_a_file_is_cut() {
        assert_eq!(name_of(&format!("{}.png", "a".repeat(200))).len(), 100);
    }
}
