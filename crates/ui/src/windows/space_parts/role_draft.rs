//! What somebody changed about a role and did not save yet.

use veyvox_domain::permissions::{Permissions, role_version};
use veyvox_protocol::{Role, spaces::ChangeRole};

/// Everything that was not changed follows the role, which others can change meanwhile.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Draft {
    pub(crate) name: Option<String>,
    pub(crate) color: Option<String>,
    pub(crate) mentionable: Option<bool>,
    pub(crate) hoisted: Option<bool>,
    permissions: Option<Edited>,
}

/// Permissions, and those the change began with. The server refuses it if they are others
/// by then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Edited {
    from: Permissions,
    to: Permissions,
}

impl Draft {
    pub(crate) fn permissions(&self, role: &Role) -> Permissions {
        let saved = role.permissions.unwrap_or_default();
        self.permissions.map_or(saved, |edited| edited.to)
    }

    pub(crate) fn set_permissions(&mut self, role: &Role, to: Permissions) {
        let saved = role.permissions.unwrap_or_default();
        let from = self.permissions.map_or(saved, |edited| edited.from);
        self.permissions = (from != to).then_some(Edited { from, to });
    }

    /// Somebody else changed them: theirs are shown again.
    pub(crate) fn drop_permissions(&mut self) {
        self.permissions = None;
    }

    /// The role with the changes.
    pub(crate) fn over(&self, role: &Role) -> Role {
        Role {
            name: self.name.clone().unwrap_or_else(|| role.name.clone()),
            color: self.color.clone().unwrap_or_else(|| role.color.clone()),
            mentionable: self.mentionable.unwrap_or(role.mentionable),
            hoisted: self.hoisted.unwrap_or(role.hoisted),
            permissions: Some(self.permissions(role)),
            ..role.clone()
        }
    }

    /// What has to be sent, if anything is different.
    pub(crate) fn change(&self, role: &Role) -> Option<ChangeRole> {
        let name = self.name.as_deref().map(str::trim);
        let change = ChangeRole {
            name: name.filter(|name| *name != role.name).map(str::to_owned),
            color: self.color.clone().filter(|color| *color != role.color),
            mentionable: self.mentionable.filter(|is_on| *is_on != role.mentionable),
            hoisted: self.hoisted.filter(|is_on| *is_on != role.hoisted),
            permissions: self.permissions.map(|edited| edited.to.to_string()),
            permissions_version: self.permissions.map(|edited| role_version(edited.from)),
            ..ChangeRole::default()
        };
        (!change.is_empty()).then_some(change)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn role(permissions: Permissions) -> Role {
        serde_json::from_value(json!({
            "id": "5", "spaceId": "1", "name": "Team", "color": "#b9bbbe", "position": 1,
            "permissions": permissions, "isEveryone": false, "mentionable": false,
            "hoisted": true, "createdAt": 0,
        }))
        .unwrap()
    }

    #[test]
    fn only_what_is_different_is_sent() {
        let role = role(Permissions::VIEW_CHANNEL);
        let draft = Draft {
            name: Some(" Team ".to_owned()),
            hoisted: Some(true),
            ..Draft::default()
        };
        assert_eq!(draft.change(&role), None);

        let draft = Draft {
            color: Some("#fda4af".to_owned()),
            mentionable: Some(true),
            ..draft
        };
        let expected = ChangeRole {
            color: Some("#fda4af".to_owned()),
            mentionable: Some(true),
            ..ChangeRole::default()
        };
        assert_eq!(draft.change(&role), Some(expected));
    }

    #[test]
    fn a_change_of_permissions_names_those_it_began_with() {
        let begun = role(Permissions::VIEW_CHANNEL);
        let next = Permissions::VIEW_CHANNEL | Permissions::SPEAK;
        let mut draft = Draft::default();
        draft.set_permissions(&begun, next);

        // Somebody else saves theirs.
        let later = role(Permissions::CONNECT);
        assert_eq!(draft.permissions(&later), next);
        let change = draft.change(&later).unwrap();
        assert_eq!(change.permissions, Some(next.to_string()));
        assert_eq!(
            change.permissions_version,
            Some(role_version(Permissions::VIEW_CHANNEL))
        );
    }

    #[test]
    fn permissions_that_are_changed_back_follow_the_role_again() {
        let begun = role(Permissions::VIEW_CHANNEL);
        let mut draft = Draft::default();
        draft.set_permissions(&begun, Permissions::empty());
        draft.set_permissions(&begun, Permissions::VIEW_CHANNEL);
        assert_eq!(draft, Draft::default());

        let later = role(Permissions::CONNECT);
        assert_eq!(draft.permissions(&later), Permissions::CONNECT);
    }

    #[test]
    fn after_a_conflict_there_are_the_permissions_of_the_other() {
        let mut draft = Draft {
            name: Some("Crew".to_owned()),
            ..Draft::default()
        };
        draft.set_permissions(&role(Permissions::VIEW_CHANNEL), Permissions::empty());
        draft.drop_permissions();

        let shown = draft.over(&role(Permissions::CONNECT));
        assert_eq!(shown.permissions, Some(Permissions::CONNECT));
        assert_eq!(shown.name, "Crew");
    }
}
