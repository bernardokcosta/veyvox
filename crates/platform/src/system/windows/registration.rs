//! What Windows knows about the app: that it opens its links, and whose its notices are.
//!
//! All of it is of this person only, below `HKEY_CURRENT_USER`, so nobody has to allow it.

use std::path::Path;

use windows::{Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID, core::HSTRING};
use windows_registry::{CURRENT_USER, Result};

use crate::identity::{Identity, SCHEMES};

const CLASSES: &str = r"Software\Classes";

/// Tells Windows who this program is, for its place in the taskbar and its notices.
pub(crate) fn introduce(identity: &Identity) {
    let id = HSTRING::from(&identity.id);
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: The text lives longer than the call.
    let result = unsafe { SetCurrentProcessExplicitAppUserModelID(&id) };
    if let Err(error) = result {
        tracing::warn!(%error, "Windows does not know which app this is");
    }
}

/// Writes down who sends notices, with this picture, and what opens the links of the app.
pub(crate) fn register(identity: &Identity, icon: &Path) {
    let result = std::env::current_exe()
        .map_err(|error| error.to_string())
        .and_then(|program| {
            register_at(CLASSES, identity, &program, icon).map_err(|error| error.to_string())
        });
    if let Err(error) = result {
        tracing::warn!(%error, "Windows does not know the links or notices of the app");
    }
}

fn register_at(classes: &str, identity: &Identity, program: &Path, icon: &Path) -> Result<()> {
    let sender = CURRENT_USER.create(format!(r"{classes}\AppUserModelId\{}", identity.id))?;
    sender.set_string("DisplayName", &identity.name)?;
    sender.set_string("IconUri", icon.display().to_string())?;
    if !identity.is_real {
        return Ok(());
    }

    for scheme in SCHEMES {
        let class = CURRENT_USER.create(format!(r"{classes}\{scheme}"))?;
        class.set_string("", format!("URL:{scheme}"))?;
        // Without this value the rest means nothing to Windows.
        class.set_string("URL Protocol", "")?;
        let command = class.create(r"shell\open\command")?;
        command.set_string("", format!("\"{}\" \"%1\"", program.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::testing::Root;

    fn text(root: &Root, path: &str, name: &str) -> Option<String> {
        let key = CURRENT_USER.open(format!(r"{}\{path}", root.path)).ok()?;
        key.get_string(name).ok()
    }

    #[test]
    fn windows_opens_the_links_of_the_app_with_it() {
        let root = Root::new();
        let (program, icon) = (Path::new(r"C:\a b\veyvox.exe"), Path::new(r"C:\icon.png"));

        register_at(&root.path, &Identity::real(), program, icon).unwrap();

        for scheme in SCHEMES {
            assert_eq!(text(&root, scheme, "URL Protocol"), Some(String::new()));
            assert_eq!(
                text(&root, &format!(r"{scheme}\shell\open\command"), ""),
                Some(r#""C:\a b\veyvox.exe" "%1""#.to_owned())
            );
        }
        let sender = r"AppUserModelId\io.github.bernardokcosta.veyvox";
        assert_eq!(
            text(&root, sender, "DisplayName"),
            Some("Veyvox".to_owned())
        );
        assert_eq!(
            text(&root, sender, "IconUri"),
            Some(r"C:\icon.png".to_owned())
        );
    }

    #[test]
    fn an_app_beside_the_real_one_takes_no_links() {
        let root = Root::new();
        let identity = Identity::beside(Path::new("x"));

        register_at(&root.path, &identity, Path::new("p"), Path::new("i")).unwrap();

        assert_eq!(text(&root, "veyvox", ""), None);
    }
}
