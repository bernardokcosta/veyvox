//! What the app is called wherever a system asks for a name. Only here.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};

/// What people read.
pub const NAME: &str = "Veyvox";
/// What systems tell programs apart by: the same as the app had before it was written in
/// Rust, so that it stays the same program for them.
pub const ID: &str = "io.github.bernardokcosta.veyvox";
/// Where the source code is, if the server does not say it.
pub const SOURCE: &str = "https://github.com/bernardokcosta/veyvox";
/// What links into the app start with. The second one is from before it was renamed.
pub const SCHEMES: [&str; 2] = ["veyvox", "backspace"];
/// What the app was called before.
pub const OLD_NAME: &str = "Backspace Fork";

/// Which app this is: the one that people use, or one beside it that is being worked on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// What people read.
    pub name: String,
    /// What systems tell it apart by.
    pub id: String,
    /// Which running apps are the same one.
    pub key: String,
    /// Whether it is the one that people use. Only that one tells the system about itself.
    pub is_real: bool,
}

impl Identity {
    /// The app that people use.
    #[must_use]
    pub fn real() -> Self {
        Self {
            name: NAME.to_owned(),
            id: ID.to_owned(),
            key: ID.to_owned(),
            is_real: true,
        }
    }

    /// An app that keeps its things in another folder. It runs beside the real one and
    /// touches nothing of it.
    #[must_use]
    pub fn beside(folder: &Path) -> Self {
        let mut hasher = DefaultHasher::new();
        folder.hash(&mut hasher);
        let id = format!("{ID}.dev");
        Self {
            name: format!("{NAME} Dev"),
            key: format!("{id}.{:016x}", hasher.finish()),
            id,
            is_real: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_beside_the_real_one_shares_no_name_with_it() {
        let (real, one) = (Identity::real(), Identity::beside(Path::new("one")));
        let other = Identity::beside(Path::new("other"));

        assert_ne!(real.name, one.name);
        assert_ne!(real.id, one.id);
        assert_ne!(one.key, other.key);
        assert_eq!(one, Identity::beside(Path::new("one")));
    }
}
