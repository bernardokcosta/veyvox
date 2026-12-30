//! What is in the form about the own profile.

use veyvox_protocol::{ChangeAccount, Patch, Status, User};

/// How somebody appears, as they are writing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Draft {
    pub(super) display_name: String,
    pub(super) custom_status: String,
    pub(super) bio: String,
    pub(super) status: Status,
    /// The colour of the profile.
    pub(super) accent: Option<String>,
    /// The colours in place of a picture.
    pub(super) color: Option<String>,
    /// The name of a picture at the server.
    pub(super) avatar: Option<String>,
    pub(super) banner: Option<String>,
}

impl Draft {
    pub(super) fn of(user: &User) -> Self {
        let text = |text: &Option<String>| text.clone().unwrap_or_default();
        Self {
            display_name: text(&user.display_name),
            custom_status: text(&user.custom_status),
            bio: text(&user.bio),
            // Nobody chooses to be away while they are here.
            status: match user.status {
                Status::Offline => Status::Online,
                status => status,
            },
            accent: user.accent_color.clone(),
            color: user.avatar_color.clone(),
            avatar: user.avatar.clone(),
            banner: user.banner.clone(),
        }
    }

    /// What the server has to change so that the account is like this.
    pub(super) fn change(&self, saved: &Self) -> ChangeAccount {
        let text = |new: &str, old: &str| {
            let new = Some(new.trim()).filter(|text| !text.is_empty());
            changed(new, Some(old).filter(|text| !text.is_empty()))
        };
        let choice =
            |new: &Option<String>, old: &Option<String>| changed(new.as_deref(), old.as_deref());
        ChangeAccount {
            display_name: text(&self.display_name, &saved.display_name),
            custom_status: text(&self.custom_status, &saved.custom_status),
            bio: text(&self.bio, &saved.bio),
            status: (self.status != saved.status).then_some(self.status),
            accent_color: choice(&self.accent, &saved.accent),
            avatar_color: choice(&self.color, &saved.color),
            avatar: choice(&self.avatar, &saved.avatar),
            banner: choice(&self.banner, &saved.banner),
            ..ChangeAccount::default()
        }
    }
}

fn changed(new: Option<&str>, old: Option<&str>) -> Patch<String> {
    match new {
        new if new == old => Patch::Keep,
        Some(new) => Patch::Set(new.to_owned()),
        None => Patch::Clear,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> Draft {
        Draft {
            display_name: "Alice".to_owned(),
            custom_status: String::new(),
            bio: "Hello".to_owned(),
            status: Status::Online,
            accent: Some("#7c6cf6".to_owned()),
            color: None,
            avatar: Some("a.webp".to_owned()),
            banner: None,
        }
    }

    #[test]
    fn only_what_is_different_is_changed() {
        let draft = Draft {
            status: Status::Idle,
            custom_status: " away ".to_owned(),
            banner: Some("b.webp".to_owned()),
            ..saved()
        };
        assert_eq!(
            draft.change(&saved()),
            ChangeAccount {
                status: Some(Status::Idle),
                custom_status: Patch::Set("away".to_owned()),
                banner: Patch::Set("b.webp".to_owned()),
                ..ChangeAccount::default()
            }
        );
    }

    #[test]
    fn what_was_emptied_is_cleared() {
        let draft = Draft {
            bio: " ".to_owned(),
            accent: None,
            avatar: None,
            ..saved()
        };
        assert_eq!(
            draft.change(&saved()),
            ChangeAccount {
                bio: Patch::Clear,
                accent_color: Patch::Clear,
                avatar: Patch::Clear,
                ..ChangeAccount::default()
            }
        );
    }

    #[test]
    fn blanks_around_a_text_change_nothing() {
        let draft = Draft {
            display_name: "Alice ".to_owned(),
            ..saved()
        };
        assert_eq!(draft.change(&saved()), ChangeAccount::default());
    }
}
