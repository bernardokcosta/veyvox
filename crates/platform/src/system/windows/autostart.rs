//! The list of programs that Windows starts when somebody signs in.

use std::path::{Path, PathBuf};

use windows_registry::{CURRENT_USER, Key, Type};

use crate::{
    autostart::{AutostartError, Entry, HIDDEN},
    identity::{Identity, OLD_NAME},
};

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion";
const RUN: &str = "Run";
/// What somebody turned off in the settings or in the Task Manager is marked here.
const APPROVED: &str = r"Explorer\StartupApproved\Run";

pub(crate) struct Entries {
    /// Where both lists are.
    root: String,
    name: String,
    /// What the app was called before.
    old_name: Option<&'static str>,
    program: PathBuf,
}

impl Entries {
    pub(crate) fn new(identity: &Identity) -> Option<Self> {
        let program = std::env::current_exe()
            .inspect_err(|error| tracing::warn!(%error, "nobody knows where the app is"))
            .ok()?;
        Some(Self {
            root: EXPLORER.to_owned(),
            name: identity.name.clone(),
            old_name: identity.is_real.then_some(OLD_NAME),
            program,
        })
    }

    pub(crate) fn read(&self) -> Entry {
        self.command(&self.name)
            .map_or_else(Entry::default, |command| Entry {
                is_on: self.is_approved(&self.name),
                is_hidden: Some(command.ends_with(HIDDEN)),
            })
    }

    pub(crate) fn write(&self, is_on: bool, is_hidden: bool) -> Result<(), AutostartError> {
        let run = self.create(RUN).map_err(AutostartError::new)?;
        if is_on {
            run.set_string(&self.name, self.line(is_hidden))
                .map_err(AutostartError::new)?;
        } else if self.command(&self.name).is_some() {
            run.remove_value(&self.name).map_err(AutostartError::new)?;
        }
        // Whoever turned it off elsewhere wants it back now.
        self.forget_mark(&self.name);
        Ok(())
    }

    pub(crate) fn renew(&self) {
        let result = self.rename().and_then(|()| self.correct());
        if let Err(error) = result {
            tracing::warn!(%error, "the entry of an older version stays");
        }
    }

    /// Gives the entry of the old name the new one, turned off or not.
    fn rename(&self) -> windows_registry::Result<()> {
        let Some(old) = self.old_name else {
            return Ok(());
        };
        let Some(command) = self.command(old) else {
            return Ok(());
        };
        // Written before the old one is removed: interrupted, this runs again.
        if self.command(&self.name).is_none() {
            if let Some(mark) = self.mark(old) {
                let approved = self.create(APPROVED)?;
                approved.set_bytes(&self.name, Type::Bytes, &mark)?;
            }
            let line = self.line(command.ends_with(HIDDEN));
            self.create(RUN)?.set_string(&self.name, line)?;
        }
        self.create(RUN)?.remove_value(old)?;
        self.forget_mark(old);
        Ok(())
    }

    /// Leads the entry to this program if the one that it names is gone.
    fn correct(&self) -> windows_registry::Result<()> {
        let Some(command) = self.command(&self.name) else {
            return Ok(());
        };
        if program_of(&command).is_some_and(Path::exists) {
            return Ok(());
        }
        let line = self.line(command.ends_with(HIDDEN));
        self.create(RUN)?.set_string(&self.name, line)
    }

    fn line(&self, is_hidden: bool) -> String {
        let program = self.program.display();
        if is_hidden {
            format!("\"{program}\" {HIDDEN}")
        } else {
            format!("\"{program}\"")
        }
    }

    fn command(&self, name: &str) -> Option<String> {
        self.open(RUN)?.get_string(name).ok()
    }

    fn mark(&self, name: &str) -> Option<Vec<u8>> {
        let mark = self.open(APPROVED)?.get_value(name).ok()?;
        Some(mark.to_vec())
    }

    /// An odd number means that somebody turned it off.
    fn is_approved(&self, name: &str) -> bool {
        let mark = self.mark(name);
        mark.is_none_or(|mark| mark.first().is_none_or(|it| it % 2 == 0))
    }

    fn forget_mark(&self, name: &str) {
        if self.mark(name).is_some()
            && let Err(error) = self
                .create(APPROVED)
                .and_then(|marks| marks.remove_value(name))
        {
            tracing::warn!(%error, "Windows still says that it is turned off");
        }
    }

    fn open(&self, list: &str) -> Option<Key> {
        CURRENT_USER.open(self.path(list)).ok()
    }

    fn create(&self, list: &str) -> windows_registry::Result<Key> {
        CURRENT_USER.create(self.path(list))
    }

    fn path(&self, list: &str) -> String {
        format!(r"{}\{list}", self.root)
    }
}

/// The program that a line starts.
fn program_of(line: &str) -> Option<&Path> {
    let program = match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?.0,
        None => line.split_whitespace().next()?,
    };
    Some(Path::new(program))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::testing::Root;

    fn entries(root: &Root) -> Entries {
        Entries {
            root: root.path.clone(),
            name: "Veyvox".to_owned(),
            old_name: Some("Backspace Fork"),
            program: std::env::current_exe().unwrap(),
        }
    }

    fn turned_off(entries: &Entries, name: &str) {
        let marks = entries.create(APPROVED).unwrap();
        marks.set_bytes(name, Type::Bytes, &[3; 12]).unwrap();
    }

    const fn on(is_hidden: bool) -> Entry {
        Entry {
            is_on: true,
            is_hidden: Some(is_hidden),
        }
    }

    #[test]
    fn it_is_off_until_somebody_turns_it_on() {
        let root = Root::new();
        let entries = entries(&root);
        assert_eq!(entries.read(), Entry::default());

        entries.write(true, true).unwrap();
        assert_eq!(entries.read(), on(true));
        entries.write(true, false).unwrap();
        assert_eq!(entries.read(), on(false));
        entries.write(false, true).unwrap();
        assert_eq!(entries.read(), Entry::default());
        entries.write(false, true).unwrap();
    }

    #[test]
    fn what_somebody_turned_off_in_windows_is_off_until_it_is_turned_on_here() {
        let root = Root::new();
        let entries = entries(&root);
        entries.write(true, false).unwrap();
        turned_off(&entries, "Veyvox");
        assert!(!entries.read().is_on);

        entries.write(true, false).unwrap();

        assert!(entries.read().is_on);
    }

    #[test]
    fn the_entry_of_the_old_name_gets_the_new_one() {
        let root = Root::new();
        let entries = entries(&root);
        let run = entries.create(RUN).unwrap();
        run.set_string("Backspace Fork", "\"C:\\old.exe\" --hidden")
            .unwrap();

        entries.renew();

        assert_eq!(entries.read(), on(true));
        assert_eq!(entries.command("Veyvox"), Some(entries.line(true)));
        assert_eq!(entries.command("Backspace Fork"), None);
    }

    #[test]
    fn an_old_entry_that_is_turned_off_stays_off() {
        let root = Root::new();
        let entries = entries(&root);
        let run = entries.create(RUN).unwrap();
        run.set_string("Backspace Fork", "\"C:\\old.exe\"").unwrap();
        turned_off(&entries, "Backspace Fork");

        entries.renew();

        assert!(entries.command("Veyvox").is_some());
        assert!(!entries.read().is_on);
        assert_eq!(entries.mark("Backspace Fork"), None);
    }

    #[test]
    fn an_entry_that_leads_nowhere_is_corrected_and_another_is_left_alone() {
        let root = Root::new();
        let entries = entries(&root);
        let run = entries.create(RUN).unwrap();
        run.set_string("Veyvox", "\"C:\\not there\\veyvox.exe\" --hidden")
            .unwrap();
        entries.renew();
        assert_eq!(entries.command("Veyvox"), Some(entries.line(true)));

        let other = std::env::var("ComSpec").unwrap();
        run.set_string("Veyvox", &other).unwrap();
        entries.renew();
        assert_eq!(entries.command("Veyvox"), Some(other));
    }
}
