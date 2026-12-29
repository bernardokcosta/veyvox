//! What runs on the computer.
//!
//! Only names and places of programs are looked at, and only on this computer: what is told
//! to others is the game that was recognized.

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
mod system;
mod wine;

use std::path::{Path, PathBuf};

use crate::library::key;

pub(crate) use system::{find, list, own, program_of};
pub(crate) use wine::Wine;

/// A running program.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Process {
    pub(crate) id: u32,
    /// The name of its program.
    pub(crate) name: String,
    /// Where its program is, where the system tells.
    pub(crate) program: Option<PathBuf>,
    /// For programs of Windows that run on another system.
    pub(crate) wine: Option<Wine>,
    /// How it was started, in lower case and with `/` in all paths.
    command: String,
    /// The names it can be known by, in lower case.
    names: Vec<String>,
}

impl Process {
    pub(crate) fn named(id: u32, name: impl Into<String>) -> Self {
        let name = name.into();

        Self {
            id,
            names: vec![name.to_lowercase()],
            name,
            ..Self::default()
        }
    }

    pub(crate) fn with_program(mut self, program: impl Into<PathBuf>) -> Self {
        self.program = Some(program.into());
        self
    }

    pub(crate) fn with_command(mut self, command: &str) -> Self {
        self.command = command.to_lowercase().replace('\\', "/");
        self
    }

    pub(crate) fn with_wine(mut self, wine: Wine) -> Self {
        self.names.truncate(1);
        let programs = wine.programs.iter();
        self.names.extend(programs.map(|name| name.to_lowercase()));
        self.wine = Some(wine);
        self
    }

    /// All names it can be known by, in lower case: under Wine the program that is asked
    /// for is not the one that runs.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    /// Whether it was started with this, which is in lower case.
    pub(crate) fn command_has(&self, part: &str) -> bool {
        self.command.contains(part)
    }

    /// How it was started, in lower case and with `/` in all paths.
    pub(crate) fn command(&self) -> &str {
        &self.command
    }

    /// Where its program is, to compare with folders.
    pub(crate) fn place(&self) -> Option<String> {
        self.program.as_deref().map(key)
    }

    /// The folder it works in, to compare with others. Only known under Wine.
    pub(crate) fn folder(&self) -> Option<&Path> {
        self.wine.as_ref()?.folder.as_deref()
    }
}

/// What a system tells about a process.
#[cfg_attr(
    not(any(target_os = "linux", test)),
    expect(dead_code, reason = "Linux tells it all")
)]
#[derive(Debug, Default)]
struct Facts {
    program: Option<PathBuf>,
    /// The words it was started with.
    words: Vec<String>,
    /// The name the system has for it, which can be cut.
    short_name: Option<String>,
}

#[cfg_attr(
    not(any(target_os = "linux", test)),
    expect(dead_code, reason = "Linux tells it all")
)]
impl Facts {
    /// Nothing for what has no program, like the parts of the kernel.
    fn process(self, id: u32, folder: impl FnOnce() -> Option<PathBuf>) -> Option<Process> {
        let programs = wine::programs(
            self.program.as_deref(),
            &self.words,
            self.short_name.as_deref(),
        );

        let mut process = Process::named(id, self.name()?).with_command(&self.words.join(" "));
        process.program = self.program;
        if !programs.is_empty() {
            process = process.with_wine(Wine {
                programs,
                folder: folder(),
            });
        }

        Some(process)
    }

    /// The name that says most: the system cuts the one it keeps itself.
    fn name(&self) -> Option<String> {
        let program = self.program.as_deref().and_then(Path::file_name);
        let program = program.map(|name| name.to_string_lossy().into_owned());

        program
            .or_else(|| self.words.first().and_then(|word| wine::file_name(word)))
            .or_else(|| self.short_name.clone())
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::program(Some("/games/osu!/osu!.exe"), &[], None, Some("osu!.exe"))]
    #[case::mounted(Some("/tmp/.mount_superTuxKXYZ/usr/bin/supertux2"), &[], None, Some("supertux2"))]
    #[case::started_as(None, &["/usr/bin/python3", "-m", "http.server"], None, Some("python3"))]
    #[case::started_as_windows_path(None, &[r"Z:\g\StarRail.exe"], None, Some("StarRail.exe"))]
    #[case::cut(None, &[], Some("minecraft-launc"), Some("minecraft-launc"))]
    #[case::part_of_the_kernel(None, &[], None, None)]
    fn a_process_has_the_name_that_says_most(
        #[case] program: Option<&str>,
        #[case] words: &[&str],
        #[case] short_name: Option<&str>,
        #[case] expected: Option<&str>,
    ) {
        let facts = Facts {
            program: program.map(PathBuf::from),
            words: words.iter().map(|word| (*word).to_owned()).collect(),
            short_name: short_name.map(str::to_owned),
        };

        let process = facts.process(1, || None);
        assert_eq!(process.map(|process| process.name).as_deref(), expected);
    }

    #[test]
    fn only_wine_programs_are_asked_for_their_folder() {
        let facts = |program: &str, word: &str| Facts {
            program: Some(program.into()),
            words: vec![word.to_owned()],
            short_name: None,
        };
        let folder = || Some(PathBuf::from("/games/hsr"));

        let game = facts("/r/wine64-preloader", r"Z:\g\StarRail.exe").process(5, folder);
        assert_eq!(
            game.as_ref().and_then(Process::folder),
            Some(Path::new("/games/hsr"))
        );
        assert_eq!(
            game.expect("a process").names().collect::<Vec<_>>(),
            ["wine64-preloader", "starrail.exe"]
        );

        let shell = facts("/usr/bin/bash", "bash").process(6, || unreachable!("it is no game"));
        assert_eq!(shell.and_then(|process| process.wine), None);
    }

    #[test]
    fn this_program_is_among_those_that_run() {
        let id = std::process::id();
        let path = std::env::current_exe().expect("this program");
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());

        let listed = list().into_iter().find(|process| process.id == id);
        assert_eq!(listed.map(|process| process.name), name);
        assert_eq!(find(id).map(|process| process.name), name);
        // The system may know it by another way through its links.
        let real = |path: &Path| path.canonicalize().expect("a program");
        assert_eq!(program_of(id).as_deref().map(real), Some(real(&path)));
        assert!(
            own()
                .iter()
                .any(|process| process.id == id && process.program.is_some())
        );
    }

    #[test]
    fn a_process_that_is_gone_is_not_found() {
        assert_eq!(find(u32::MAX - 2), None);
        assert_eq!(program_of(u32::MAX - 2), None);
    }
}
