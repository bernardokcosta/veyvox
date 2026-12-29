//! The lists of games on this computer: the one that came with the program and the newest
//! one that was fetched.

use std::{fs, io, path::PathBuf};

use super::Dictionary;

/// Named as the program before this one did, so what it fetched is used on.
const LIST: &str = "games-cache.json";
const TAG: &str = "games-cache-etag.txt";

/// Where the fetched list is kept.
#[derive(Debug, Clone)]
pub(crate) struct Shelf {
    folder: PathBuf,
}

impl Shelf {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The newest list there is. If `shipped` is, it is kept as well, so what is fetched
    /// later is compared with it.
    pub(crate) fn best(&self, shipped: &str) -> Option<Dictionary> {
        let fetched = fs::read_to_string(self.folder.join(LIST)).ok();
        let fetched = fetched.and_then(|text| Dictionary::read(&text));
        let ours = Dictionary::read(shipped);

        match (fetched, ours) {
            (Some(fetched), Some(ours)) if fetched.version >= ours.version => Some(fetched),
            (fetched, None) => fetched,
            (_, Some(ours)) => {
                if let Err(error) = self.keep(shipped) {
                    tracing::warn!(%error, "the list of games was not kept");
                }

                Some(ours)
            }
        }
    }

    /// Keeps a list, whole or not at all.
    pub(crate) fn keep(&self, text: &str) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let unfinished = self.folder.join(format!("{LIST}.tmp"));
        fs::write(&unfinished, text)?;

        fs::rename(unfinished, self.folder.join(LIST))
    }

    /// By what the place it comes from tells if there is another list by now.
    pub(crate) fn tag(&self) -> Option<String> {
        let tag = fs::read_to_string(self.folder.join(TAG)).ok()?;

        Some(tag.trim().to_owned()).filter(|tag| !tag.is_empty())
    }

    /// Without it the list is only fetched once more than needed.
    pub(crate) fn keep_tag(&self, tag: &str) {
        if let Err(error) = fs::write(self.folder.join(TAG), tag) {
            tracing::debug!(%error, "the tag of the list of games was not kept");
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const OLD: &str =
        r#"{"version": 1, "games": [{"id": "old", "name": "Old", "processes": ["o"]}]}"#;
    const NEW: &str =
        r#"{"version": 2, "games": [{"id": "new", "name": "New", "processes": ["n"]}]}"#;

    #[rstest]
    #[case::ours_is_newer(Some(OLD), NEW, Some(2), Some(2))]
    #[case::fetched_is_newer(Some(NEW), OLD, Some(2), Some(2))]
    #[case::nothing_fetched(None, OLD, Some(1), Some(1))]
    #[case::fetched_is_broken(Some("{ not json"), OLD, Some(1), Some(1))]
    #[case::only_the_fetched_works(Some(OLD), "nope", Some(1), Some(1))]
    #[case::none_works(None, "nope", None, None)]
    fn the_newest_list_wins_and_is_kept(
        #[case] fetched: Option<&str>,
        #[case] shipped: &str,
        #[case] expected: Option<u64>,
        #[case] kept: Option<u64>,
    ) {
        let folder = tempfile::tempdir().expect("a folder");
        if let Some(fetched) = fetched {
            fs::write(folder.path().join(LIST), fetched).expect("written");
        }

        let best = Shelf::new(folder.path().to_owned()).best(shipped);

        assert_eq!(best.map(|list| list.version), expected);
        let now = fs::read_to_string(folder.path().join(LIST)).unwrap_or_default();
        assert_eq!(Dictionary::read(&now).map(|list| list.version), kept);
    }

    #[test]
    fn a_tag_is_kept_without_the_space_around_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let shelf = Shelf::new(folder.path().to_owned());

        assert_eq!(shelf.tag(), None);
        shelf.keep_tag(" \"abc\"\n");
        assert_eq!(shelf.tag().as_deref(), Some("\"abc\""));
        shelf.keep_tag("\n");
        assert_eq!(shelf.tag(), None);
    }
}
