//! Starting this program once more, when it ends.

use std::{
    env, io,
    path::PathBuf,
    process::{Command, Stdio},
};

use veyvox_platform::autostart::HIDDEN;
use veyvox_ui::Trouble;

/// Waits for the one that ends, instead of handing over to it.
pub(crate) const RESTARTED: &str = "--restarted";
/// The same, from an installer.
pub(crate) const UPDATED: &str = "--updated";
/// Begins with choosing a server.
pub(crate) const CHOOSE_SERVER: &str = "--choose-server";
/// Offers help. What is wrong follows after a `=`.
const RECOVERY: &str = "--recovery";

/// What an `AppImage` tells about itself. The next one says it itself.
const OF_APP_IMAGE: [&str; 4] = ["APPIMAGE", "APPDIR", "ARGV0", "OWD"];
/// Draws without the graphics card: the first is for the window on Windows, the second for
/// OpenGL on Linux.
const WITHOUT_CARD: [(&str, &str); 2] = [
    ("ANYRENDER_SKIA_BACKEND", "software"),
    ("LIBGL_ALWAYS_SOFTWARE", "1"),
];

/// A start of this program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Restart {
    /// Which file, if it is not this one any more.
    program: Option<PathBuf>,
    arguments: Vec<String>,
    is_without_card: bool,
}

impl Restart {
    /// The app as it always is.
    pub(crate) fn usual(is_hidden: bool) -> Self {
        let mut arguments = vec![RESTARTED.to_owned()];
        if is_hidden {
            arguments.push(HIDDEN.to_owned());
        }
        Self {
            program: None,
            arguments,
            is_without_card: false,
        }
    }

    /// A version that was just installed.
    pub(crate) fn updated(program: PathBuf) -> Self {
        Self {
            program: Some(program),
            arguments: vec![UPDATED.to_owned()],
            is_without_card: false,
        }
    }

    /// The app, but another server first.
    pub(crate) fn choosing_server() -> Self {
        let mut restart = Self::usual(false);
        restart.arguments.push(CHOOSE_SERVER.to_owned());
        restart
    }

    /// The window that helps. It has to work whatever is wrong, so it asks nothing of the
    /// graphics card.
    pub(crate) fn recovery(trouble: Trouble) -> Self {
        Self {
            program: None,
            arguments: vec![
                RESTARTED.to_owned(),
                format!("{RECOVERY}={}", trouble.code()),
            ],
            is_without_card: true,
        }
    }

    pub(crate) fn without_card(self, is_without_card: bool) -> Self {
        Self {
            is_without_card,
            ..self
        }
    }

    /// Does not wait for it.
    pub(crate) fn run(self) -> io::Result<()> {
        let program = match self.program {
            Some(program) => program,
            None => this_program()?,
        };
        let mut command = Command::new(program);
        command
            .args(self.arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for name in OF_APP_IMAGE {
            command.env_remove(name);
        }
        let (own, value) = WITHOUT_CARD[0];
        // Only this app sets that one, so the others are its own too.
        let was_without_card = env::var(own).is_ok_and(|now| now == value);
        for (name, value) in WITHOUT_CARD {
            if self.is_without_card {
                command.env(name, value);
            } else if was_without_card {
                command.env_remove(name);
            }
        }
        command.spawn().map(drop)
    }
}

/// The program inside of an `AppImage` is only there while that runs, so it is the image that
/// starts.
fn this_program() -> io::Result<PathBuf> {
    let program = env::current_exe()?;
    let path = |name| env::var_os(name).map(PathBuf::from);
    let image = path("APPIMAGE").zip(path("APPDIR"));
    Ok(match image {
        Some((image, folder)) if program.starts_with(&folder) => image,
        _ => program,
    })
}

/// Whether the one before may still be ending.
pub(crate) fn follows(arguments: &[String]) -> bool {
    arguments.iter().any(|it| it == RESTARTED || it == UPDATED)
}

/// What is wrong, if this start is to help.
pub(crate) fn trouble(arguments: &[String]) -> Option<Trouble> {
    arguments.iter().find_map(|argument| {
        let code = argument.strip_prefix(RECOVERY)?;
        let trouble = code.strip_prefix('=').and_then(Trouble::from_code);
        Some(trouble.unwrap_or(Trouble::NotStarted))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_that_helps_learns_what_is_wrong() {
        let restart = Restart::recovery(Trouble::Stuck);
        assert_eq!(trouble(&restart.arguments), Some(Trouble::Stuck));
        assert!(follows(&restart.arguments) && restart.is_without_card);

        let typed = |argument: &str| trouble(&[argument.to_owned()]);
        assert_eq!(typed("--recovery"), Some(Trouble::NotStarted));
        assert_eq!(typed("--recovery=else"), Some(Trouble::NotStarted));
        assert_eq!(typed("veyvox://join/a"), None);
    }

    #[test]
    fn whoever_starts_again_waits_for_the_one_before() {
        for restart in [
            Restart::usual(true),
            Restart::choosing_server(),
            Restart::updated(PathBuf::from("new")),
        ] {
            assert!(follows(&restart.arguments));
            assert_eq!(trouble(&restart.arguments), None);
            assert!(!restart.is_without_card);
        }
        assert!(!follows(&[HIDDEN.to_owned()]));
    }

    #[test]
    fn an_app_that_was_hidden_comes_back_hidden() {
        let is_hidden = |restart: Restart| restart.arguments.iter().any(|it| it == HIDDEN);
        assert!(is_hidden(Restart::usual(true)));
        assert!(!is_hidden(Restart::usual(false)));
    }
}
