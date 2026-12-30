//! Processes of Linux, from `/proc`.

use std::{
    ffi::OsStr,
    fs,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

use super::{Facts, Process};

const ROOT: &str = "/proc";
/// What the system adds to the place of a file that is gone, for example after an update.
const GONE: &[u8] = b" (deleted)";

pub(crate) fn list() -> Vec<Process> {
    list_in(Path::new(ROOT))
}

pub(crate) fn find(id: u32) -> Option<Process> {
    read(Path::new(ROOT), id)
}

pub(crate) fn program_of(id: u32) -> Option<PathBuf> {
    link(&folder_of(Path::new(ROOT), id).join("exe"))
}

/// Only the processes of who runs this program.
pub(crate) fn own() -> Vec<Process> {
    let root = Path::new(ROOT);
    let user = fs::metadata(root.join("self"))
        .ok()
        .map(|about| about.uid());

    own_in(root, user)
}

fn own_in(root: &Path, user: Option<u32>) -> Vec<Process> {
    let mut processes = list_in(root);
    processes.retain(|process| {
        let about = fs::metadata(folder_of(root, process.id));
        user.is_some() && about.ok().map(|about| about.uid()) == user
    });
    processes
}

fn list_in(root: &Path) -> Vec<Process> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut ids: Vec<u32> = entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .collect();
    ids.sort_unstable();

    ids.into_iter().filter_map(|id| read(root, id)).collect()
}

/// Any of it can be missing: a process of somebody else keeps its program to itself, and
/// one that ends meanwhile has nothing left.
fn read(root: &Path, id: u32) -> Option<Process> {
    let folder = folder_of(root, id);
    let words = fs::read(folder.join("cmdline")).unwrap_or_default();
    let words = words
        .split(|byte| *byte == 0)
        .filter(|word| !word.is_empty());
    let short_name = fs::read(folder.join("comm")).unwrap_or_default();
    let short_name = String::from_utf8_lossy(&short_name).trim().to_owned();
    let facts = Facts {
        program: link(&folder.join("exe")),
        words: words
            .map(|word| String::from_utf8_lossy(word).into_owned())
            .collect(),
        short_name: Some(short_name).filter(|name| !name.is_empty()),
    };

    facts.process(id, || link(&folder.join("cwd")))
}

fn folder_of(root: &Path, id: u32) -> PathBuf {
    root.join(id.to_string())
}

fn link(path: &Path) -> Option<PathBuf> {
    let target = fs::read_link(path).ok()?;
    let is_there = !OsStr::as_bytes(target.as_os_str()).ends_with(GONE);

    (is_there && !target.as_os_str().is_empty()).then_some(target)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[derive(Default)]
    struct Fake<'a> {
        program: Option<&'a str>,
        words: &'a [&'a str],
        short_name: &'a str,
        folder: Option<&'a str>,
    }

    fn add(root: &Path, id: u32, fake: &Fake) {
        let folder = folder_of(root, id);
        fs::create_dir(&folder).expect("a folder");
        fs::write(folder.join("cmdline"), fake.words.join("\0")).expect("written");
        fs::write(folder.join("comm"), format!("{}\n", fake.short_name)).expect("written");
        for (name, target) in [("exe", fake.program), ("cwd", fake.folder)] {
            if let Some(target) = target {
                symlink(target, folder.join(name)).expect("a link");
            }
        }
    }

    #[test]
    fn processes_are_read_with_name_program_and_command() {
        let root = tempfile::tempdir().expect("a folder");
        let game = Fake {
            program: Some("/games/osu!/osu!"),
            words: &["/games/osu!/osu!", "--Fast"],
            short_name: "osu!",
            folder: Some("/games"),
        };
        add(root.path(), 7, &game);
        add(
            root.path(),
            8,
            &Fake {
                short_name: "kworker",
                ..Fake::default()
            },
        );
        fs::create_dir(root.path().join("sys")).expect("a folder that is no process");

        let found = list_in(root.path());

        assert_eq!(
            found.iter().map(|process| process.id).collect::<Vec<_>>(),
            [7, 8]
        );
        assert_eq!(found[0].name, "osu!");
        assert_eq!(found[0].program, Some("/games/osu!/osu!".into()));
        assert_eq!(found[0].command(), "/games/osu!/osu! --fast");
        assert_eq!(found[0].folder(), None, "only asked for under Wine");
        assert_eq!(found[1].name, "kworker");
    }

    #[test]
    fn the_folder_of_a_wine_program_is_read() {
        let root = tempfile::tempdir().expect("a folder");
        let game = Fake {
            program: Some("/r/bin/wine64-preloader"),
            words: &[r"Z:\g\StarRail.exe"],
            short_name: "StarRail.exe",
            folder: Some("/home/alice/Games/HSR"),
        };
        add(root.path(), 5, &game);

        let found = read(root.path(), 5).expect("a process");
        assert_eq!(found.folder(), Some(Path::new("/home/alice/Games/HSR")));
    }

    #[test]
    fn a_program_that_was_replaced_has_no_place() {
        let root = tempfile::tempdir().expect("a folder");
        let gone = Fake {
            program: Some("/games/osu!/osu! (deleted)"),
            words: &["/games/osu!/osu!"],
            ..Fake::default()
        };
        add(root.path(), 5, &gone);

        let found = read(root.path(), 5).expect("a process");
        assert_eq!((found.program, found.name.as_str()), (None, "osu!"));
    }

    #[test]
    fn programs_of_other_people_are_not_ours() {
        let root = tempfile::tempdir().expect("a folder");
        add(
            root.path(),
            5,
            &Fake {
                short_name: "game",
                ..Fake::default()
            },
        );
        let user = fs::metadata(root.path()).expect("a folder").uid();

        assert_eq!(own_in(root.path(), Some(user)).len(), 1);
        assert_eq!(own_in(root.path(), Some(user + 1)).len(), 0);
        assert_eq!(own_in(root.path(), None).len(), 0);
    }

    #[test]
    fn without_processes_there_are_none() {
        assert_eq!(list_in(Path::new("/nowhere")), []);
    }
}
