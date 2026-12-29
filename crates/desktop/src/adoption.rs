//! Takes over what somebody had in the app before this one, which was not written in Rust.
//! Once, and without changing anything there.

use std::path::{Path, PathBuf};

use directories::BaseDirs;
use veyvox_client::{Origin, Token};
use veyvox_native::files::Files;
use veyvox_old_app::{OldApp, OldAppError};
use veyvox_platform::identity::{NAME, OLD_NAME};
use veyvox_ui::{Adopted, Device, adopt as adopted, is_new};

use crate::{keychain::Keychain, system::adopted_autostart};

/// Takes everything over at the first start. Reads files, so before there is a window.
pub(crate) fn adopt(files: &Files, keychain: &Keychain) {
    if let Some(folders) = BaseDirs::new().map(|dirs| folders(dirs.config_dir())) {
        adopt_from(&folders, files, |server, token| {
            keychain.write(server, Some(token));
        });
    }
}

/// The folders in which the old app may have kept its things, the last name first.
/// `folder` is where the system wants such folders.
fn folders(folder: &Path) -> [PathBuf; 3] {
    [NAME, OLD_NAME, "@backspace/desktop"].map(|name| folder.join(name))
}

fn adopt_from(folders: &[PathBuf], files: &Files, keep: impl FnOnce(&Origin, Token)) {
    if !is_new(|name| files.read(name)) {
        return;
    }
    let old = match OldApp::read(folders) {
        Ok(old) => old,
        Err(OldAppError::Missing) => return,
        Err(error) => {
            tracing::warn!(%error, "nothing is taken over from the app before this one");
            return;
        }
    };
    let Some((server, Adopted { texts, session })) = translate(old) else {
        tracing::warn!("the app before this one had no server that can be used");
        return;
    };
    if let Some(token) = session {
        keep(&server, token);
    }
    for (name, text) in texts {
        files.write(&name, text);
    }
    files.finish();
}

fn translate(old: OldApp) -> Option<(Origin, Adopted)> {
    let server: Origin = old.server.parse().ok()?;
    let Adopted { texts, session } = adopted(&server, &old.pages, old.language, Device::Other);

    let mut own: Vec<_> = old
        .starts_hidden
        .and_then(adopted_autostart)
        .into_iter()
        .collect();
    #[cfg(target_os = "linux")]
    if old.has_desktop_keys {
        own.push((crate::system::DESKTOP_KEYS.to_owned(), "true".to_owned()));
    }
    // The last text of the others says that everything is there.
    own.extend(texts);
    Some((
        server,
        Adopted {
            texts: own,
            session,
        },
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use veyvox_platform::keys::PLACES;
    use veyvox_ui::CODES;

    use super::*;

    fn old() -> OldApp {
        let pages = [
            ("veyvox_token", "a session"),
            (
                "veyvox-voice-settings",
                r#"{"state":{"inputDeviceId":"x"}}"#,
            ),
        ];
        OldApp {
            server: "https://example.com/".to_owned(),
            pages: pages
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .into(),
            language: Some("de".to_owned()),
            starts_hidden: Some(false),
            ..OldApp::default()
        }
    }

    #[test]
    fn everything_somebody_chose_is_there_again() {
        let (server, adopted) = translate(old()).unwrap();

        assert_eq!(server.to_string(), "https://example.com");
        assert_eq!(adopted.session.unwrap().reveal(), "a session");
        let texts: BTreeMap<_, _> = adopted.texts.into_iter().collect();
        assert!(!is_new(|name| texts.get(name).cloned()));
        assert!(texts["settings"].contains(r#""language":"de""#));
        // The system has another name for the microphone than the browser had.
        assert!(texts["adopted-calls"].contains(r#""microphone":null"#));
        assert!(texts.contains_key("autostart"));
    }

    #[test]
    fn the_settings_come_last() {
        let (_, adopted) = translate(old()).unwrap();

        let (name, _) = adopted.texts.last().unwrap();
        assert_eq!(name, "settings");
    }

    #[test]
    fn every_key_that_could_be_chosen_still_can() {
        let codes: Vec<_> = PLACES.iter().map(|place| place.code).collect();

        assert_eq!(CODES, codes);
    }

    #[test]
    fn an_address_that_is_none_leaves_the_app_as_new() {
        let old = OldApp {
            server: "file:///nowhere".to_owned(),
            ..old()
        };
        assert!(translate(old).is_none());
    }

    #[test]
    fn whoever_uses_this_app_already_keeps_what_they_have() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::open(folder.path()).unwrap();
        files.write("settings", "{}".to_owned());
        files.finish();

        adopt_from(&[Path::new("nowhere").to_owned()], &files, |_, _| {
            panic!("a session came from somewhere");
        });

        assert_eq!(files.read("settings").as_deref(), Some("{}"));
    }

    #[test]
    fn without_an_old_app_nothing_is_written() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::open(folder.path()).unwrap();

        adopt_from(&[folder.path().join("nowhere")], &files, |_, _| {
            panic!("a session came from somewhere");
        });
        files.finish();

        assert_eq!(files.read("settings"), None);
    }
}
