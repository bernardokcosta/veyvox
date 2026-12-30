//! Programs of Windows that run on another system. What the system sees is the loader; the
//! game is in how it was started.

use std::path::{Path, PathBuf};

/// The program every process of a kind has that is started by Proton: it names the game
/// after itself, and is only the program itself when it names nothing.
const SHIM: &str = "steam.exe";
const ENDING: &str = ".exe";
/// The longest name Linux keeps of a program.
const CUT: usize = 15;
/// What runs next to every program of Windows, and what games report their crashes with.
const PLUMBING: [&str; 16] = [
    "start.exe",
    "explorer.exe",
    "services.exe",
    "svchost.exe",
    "winedevice.exe",
    "plugplay.exe",
    "rpcss.exe",
    "tabtip.exe",
    "conhost.exe",
    "wineboot.exe",
    "winemenubuilder.exe",
    "rundll32.exe",
    "cmd.exe",
    "unitycrashhandler32.exe",
    "unitycrashhandler64.exe",
    "microsoftedgeupdate.exe",
];

/// A program of Windows on another system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wine {
    /// What it can be, the most likely first and at least one. Where a name with spaces
    /// begins cannot be told, so there can be several.
    pub(crate) programs: Vec<String>,
    /// The folder it works in, mostly that of the program.
    pub(crate) folder: Option<PathBuf>,
}

/// The programs of Windows a process can be. None for a process that is no such program:
/// one that only has the name of one among its words, like an editor that opens it, is not.
pub(super) fn programs(
    program: Option<&Path>,
    words: &[String],
    short_name: Option<&str>,
) -> Vec<String> {
    let loader = program.and_then(Path::file_name);
    let is_loader = loader.is_some_and(|name| is_loader(&name.to_string_lossy()));
    let is_windows = words.first().is_some_and(|word| is_windows_path(word));
    if !is_loader && !is_windows {
        return Vec::new();
    }

    let mut found = Vec::<String>::new();
    let mut add = |name: &str| {
        let name = name.trim();
        let is_known = |known: &String| known.to_lowercase() == name.to_lowercase();
        if !name.is_empty() && !is_plumbing(name) && !found.iter().any(is_known) {
            found.push(name.to_owned());
        }
    };
    // A path with spaces can be one word or several.
    for name in program_names(&words.join(" ")) {
        add(name);
        // What comes before the name in its last folder can be other words.
        for (at, _) in name.match_indices(' ') {
            add(&name[at..]);
        }
    }
    if let Some(name) = short_name.filter(|name| is_loader && !starts_with(name, "wine")) {
        add(name);
    }

    if found.iter().any(|name| !name.eq_ignore_ascii_case(SHIM)) {
        found.retain(|name| !name.eq_ignore_ascii_case(SHIM));
    }
    found
}

/// The name of a file in a path of this system or of Windows.
pub(super) fn file_name(path: &str) -> Option<String> {
    let name = if is_windows_path(path) {
        path.rsplit(['\\', '/']).next()?.trim_end_matches('"')
    } else {
        path.trim_end_matches('/').rsplit('/').next()?
    };

    Some(name.to_owned()).filter(|name| !name.is_empty())
}

/// `C:\games\game.exe`, also with a quote before it.
fn is_windows_path(text: &str) -> bool {
    let text = text.strip_prefix('"').unwrap_or(text).as_bytes();

    matches!(text, [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
}

/// `wine`, `wine64-preloader` and all others but the one that serves them.
fn is_loader(name: &str) -> bool {
    starts_with(name, "wine") && !starts_with(name, "wineserver")
}

fn starts_with(text: &str, start: &str) -> bool {
    text.get(..start.len())
        .is_some_and(|text| text.eq_ignore_ascii_case(start))
}

fn is_plumbing(name: &str) -> bool {
    let name = name.to_lowercase();
    let is_cut = name.len() == CUT;

    PLUMBING
        .iter()
        .any(|known| *known == name || (is_cut && known.starts_with(&name)))
}

/// Everything that ends like a program, from the folder it is in to a space or a quote.
fn program_names(command: &str) -> impl Iterator<Item = &str> {
    let parts = command.split_inclusive(['\\', '/', '"']);

    parts.flat_map(|part| {
        let (part, ends) = match part.char_indices().next_back() {
            Some((at, '\\' | '/')) => (&part[..at], false),
            Some((at, '"')) => (&part[..at], true),
            _ => (part, true),
        };
        let lower = part.to_ascii_lowercase();
        let mut from = 0;
        let mut searched = 0;

        std::iter::from_fn(move || {
            loop {
                let end = searched + lower[searched..].find(ENDING)? + ENDING.len();
                searched = end;
                let is_end = match part[end..].chars().next() {
                    None => ends,
                    Some(next) => next.is_whitespace(),
                };
                if is_end && end - from > ENDING.len() {
                    let name = &part[from..end];
                    from = end;
                    return Some(name.trim());
                }
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const LOADER: &str = "/home/alice/runners/soda-9.0/bin/wine64-preloader";

    fn found(program: Option<&str>, words: &[&str], short_name: Option<&str>) -> Vec<String> {
        let words: Vec<_> = words.iter().map(|word| (*word).to_owned()).collect();

        programs(program.map(Path::new), &words, short_name)
    }

    #[rstest]
    #[case::path(&[r"Z:\home\alice\Games\HSR\StarRail.exe"], Some("StarRail.exe"), &["StarRail.exe"])]
    #[case::shim(&["steam.exe", "ZenlessZoneZero.exe", "-window-mode"], Some("steam.exe"), &["ZenlessZoneZero.exe"])]
    #[case::only_the_shim(&["steam.exe"], Some("steam.exe"), &["steam.exe"])]
    #[case::bare_name(&["ZenlessZoneZero.exe", "-window-mode"], Some("ZenlessZoneZero"), &["ZenlessZoneZero.exe", "ZenlessZoneZero"])]
    #[case::only_the_cut_name(&[], Some("Stardew Valley."), &["Stardew Valley."])]
    #[case::unknown(&["wine64-preloader"], Some("wine64-preloader"), &[])]
    fn the_program_is_in_how_the_loader_was_started(
        #[case] words: &[&str],
        #[case] short_name: Option<&str>,
        #[case] expected: &[&str],
    ) {
        assert_eq!(found(Some(LOADER), words, short_name), expected);
    }

    #[rstest]
    #[case::one_word(&[r"C:\GOG Games\Stardew Valley\Stardew Valley.exe"])]
    #[case::several_words(&[r"C:\GOG", r"Games\Stardew", r"Valley\Stardew", "Valley.exe"])]
    #[case::with_arguments(&[r"C:\Program Files\Stardew Valley\Stardew Valley.exe -console"])]
    #[case::quoted(&[r#""C:\Games\Stardew Valley.exe""#, "-console"])]
    #[case::waited_for(&[
        r"C:\windows\system32\start.exe",
        "/wait",
        "/d",
        r"C:\GOG Games\Stardew Valley",
        r"C:\GOG Games\Stardew Valley\Stardew Valley.exe",
    ])]
    #[case::after_other_words(&["start.exe", "-k", "Stardew", "Valley.exe"])]
    fn a_name_with_spaces_is_found(#[case] words: &[&str]) {
        let found = found(Some(LOADER), words, None);

        assert!(
            found.iter().any(|name| name == "Stardew Valley.exe"),
            "{found:?}"
        );
        assert!(!found.iter().any(|name| name == "start.exe"), "{found:?}");
    }

    #[rstest]
    #[case(&[r"C:\windows\system32\services.exe"], "services.exe")]
    #[case(&[r"C:\windows\system32\svchost.exe", "-k", "netsvcs"], "svchost.exe")]
    #[case(&[r"C:\windows\system32\explorer.exe", "/desktop"], "explorer.exe")]
    #[case(&[r"G:\UnityCrashHandler64.exe", "--attach", "276"], "UnityCrashHandl")]
    #[case(&[r"C:\Program Files (x86)\Microsoft\EdgeUpdate\MicrosoftEdgeUpdate.exe", "/c"], "MicrosoftEdgeUp")]
    fn what_runs_next_to_every_program_is_none(#[case] words: &[&str], #[case] short_name: &str) {
        assert_eq!(found(Some(LOADER), words, Some(short_name)), [""; 0]);
    }

    #[test]
    fn a_program_is_known_without_its_loader() {
        assert_eq!(
            found(None, &[r"Z:\g\StarRail.exe"], Some("StarRail.exe")),
            ["StarRail.exe"]
        );
        let started = found(
            Some("/usr/bin/wine"),
            &["wine", "/games/StarRail.exe"],
            Some("wine"),
        );
        assert_eq!(started, ["StarRail.exe"]);
    }

    #[rstest]
    #[case::editor("/usr/bin/vim", &["vim", "StarRail.exe"], "vim")]
    #[case::server("/opt/wine/bin/wineserver", &["wineserver", "-p"], "wineserver")]
    fn other_programs_are_not_under_wine(
        #[case] program: &str,
        #[case] words: &[&str],
        #[case] short_name: &str,
    ) {
        assert_eq!(found(Some(program), words, Some(short_name)), [""; 0]);
    }

    #[rstest]
    #[case::folder_like_a_program(r"C:\a.exe\b.exe", &["b.exe"])]
    #[case::ending_inside(r"C:\a.exe.config b.exe", &["a.exe.config b.exe", "b.exe"])]
    #[case::only_the_ending(r"C:\.exe", &[])]
    #[case::other_letters(r"C:\Größe ünd.EXE", &["Größe ünd.EXE", "ünd.EXE"])]
    fn names_end_where_a_word_does(#[case] command: &str, #[case] expected: &[&str]) {
        assert_eq!(found(Some(LOADER), &[command], None), expected);
    }
}
