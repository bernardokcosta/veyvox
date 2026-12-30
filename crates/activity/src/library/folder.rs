//! Which folder a file is in.

use std::path::{Path, PathBuf};

/// A folder other paths are compared with.
///
/// The letter case does not matter, as what a program was started with can have another
/// one, and neither do links on the way to the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Folder {
    pub(crate) path: PathBuf,
    /// The path as it is compared, and where it leads if that is somewhere else.
    keys: Vec<String>,
}

impl Folder {
    pub(crate) fn new(path: PathBuf) -> Self {
        let mut keys = vec![key(&path)];
        keys.extend(path.canonicalize().ok().map(|target| key(&target)));
        keys.dedup();
        keys.retain(|key| !key.is_empty());

        Self { path, keys }
    }

    /// Whether a path, as [`key`] writes it, is the folder or in it.
    pub(crate) fn holds(&self, path: &str) -> bool {
        self.keys.iter().any(|folder| {
            let inside = path.strip_prefix(folder.as_str());
            inside.is_some_and(|inside| inside.is_empty() || inside.starts_with('/'))
        })
    }

    /// Whether a command, in lower case and with `/`, names the folder.
    pub(crate) fn is_named_in(&self, command: &str) -> bool {
        self.keys
            .iter()
            .any(|folder| command.contains(folder.as_str()))
    }

    /// Whether a command, in lower case and with `/`, names something in the folder.
    pub(crate) fn is_entered_in(&self, command: &str) -> bool {
        self.keys.iter().any(|folder| {
            let mut found = command.match_indices(folder.as_str());
            found.any(|(at, _)| command[at + folder.len()..].starts_with('/'))
        })
    }
}

/// A path as it is compared.
pub(crate) fn key(path: &Path) -> String {
    let path = path.to_string_lossy().to_lowercase().replace('\\', "/");
    // How Windows writes a path it resolved.
    let path = path.strip_prefix("//?/").unwrap_or(&path);

    path.trim_end_matches('/').to_owned()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::itself("/games/Farm", true)]
    #[case::inside("/games/Farm/bin/farm", true)]
    #[case::other_case("/GAMES/farm/bin", true)]
    #[case::windows_path(r"\games\farm\farm.exe", true)]
    #[case::neighbor("/games/Farm 2/farm", false)]
    #[case::around("/games", false)]
    fn a_folder_holds_what_is_in_it(#[case] path: &str, #[case] expected: bool) {
        let folder = Folder::new("/games/Farm/".into());

        assert_eq!(folder.holds(&key(Path::new(path))), expected);
    }

    #[test]
    fn no_folder_holds_nothing() {
        assert!(!Folder::new(PathBuf::new()).holds("/games"));
        assert!(!Folder::new(PathBuf::new()).is_named_in("/games"));
    }

    #[rstest]
    #[case("sh /games/farm/start.sh", true, true)]
    #[case("sh /games/farm", true, false)]
    #[case("sh /games/farm2/start.sh", true, false)]
    #[case("sh /games", false, false)]
    fn a_folder_can_be_named_in_a_command(
        #[case] command: &str,
        #[case] named: bool,
        #[case] entered: bool,
    ) {
        let folder = Folder::new("/games/Farm".into());

        assert_eq!(folder.is_named_in(command), named);
        assert_eq!(folder.is_entered_in(command), entered);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_leads_to_the_same_folder() {
        let root = tempfile::tempdir().expect("a folder");
        let real = root.path().join("real");
        std::fs::create_dir(&real).expect("a folder");
        std::os::unix::fs::symlink(&real, root.path().join("link")).expect("a link");

        let folder = Folder::new(root.path().join("link"));
        let real = real.canonicalize().expect("a folder");
        assert!(folder.holds(&key(&real.join("game"))));
    }
}
