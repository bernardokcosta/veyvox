//! Spaces with their members, roles and bans, and how somebody arranges theirs.

mod bots;
mod channels;
mod webhooks;

pub use channels::Scope;

use veyvox_domain::ids::{ItemId, RoleId};
use veyvox_protocol::{
    JoinRequest, Member, Role, Space,
    spaces::{
        AskToJoin, Ban, BanMember, ChangeLayout, ChangeMember, ChangeRole, ChangeSpace, CreateRole,
        CreateSpace, Decide, Decision, Invite, InvitePreview, JoinRequests, JoinSpace, Layout,
        TransferSpace,
    },
};

use super::{Answer, Api, Deserialize, Method, SpaceId, UserId, with};

impl Api {
    /// Makes a space.
    ///
    /// # Errors
    ///
    /// Refused where only admins may, and a name or description that is not all right.
    pub async fn create_space(&self, space: &CreateSpace) -> Answer<Space> {
        self.ask(Method::POST, "/spaces", Some(space)).await
    }

    /// Changes a space.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_SPACE`; some of it is only for the owner.
    pub async fn change_space(&self, id: SpaceId, change: &ChangeSpace) -> Answer<Space> {
        self.ask(Method::PATCH, &format!("/spaces/{id}"), Some(change))
            .await
    }

    /// Deletes a space with everything in it.
    ///
    /// # Errors
    ///
    /// Refused for everybody but its owner.
    pub async fn delete_space(&self, id: SpaceId) -> Answer<()> {
        self.tell(Method::DELETE, &format!("/spaces/{id}"), None::<&()>)
            .await
    }

    /// Gives a space to another member.
    ///
    /// # Errors
    ///
    /// Refused for everybody but its owner, and for somebody who is not in it.
    pub async fn transfer_space(&self, id: SpaceId, to: UserId) -> Answer<Space> {
        let to = TransferSpace {
            new_owner_id: Some(to.to_string()),
        };
        let path = format!("/spaces/{id}/transfer-ownership");
        self.ask(Method::PATCH, &path, Some(&to)).await
    }

    /// The code that lets people into a space.
    ///
    /// # Errors
    ///
    /// Refused without `CREATE_INVITE`.
    pub async fn invite_code(&self, id: SpaceId) -> Answer<String> {
        let path = format!("/spaces/{id}/invite");
        let answer: Invite = self.ask(Method::POST, &path, None::<&()>).await?;
        Ok(answer.invite_code)
    }

    /// Where an invite leads.
    ///
    /// # Errors
    ///
    /// `invite_invalid` for a code that does not work.
    pub async fn invite_preview(&self, code: &str) -> Answer<InvitePreview> {
        // A code is only letters, but whoever pastes one can paste anything.
        let code = super::utf8_percent_encode(code, super::NON_ALPHANUMERIC);
        self.get(&format!("/spaces/invite/{code}/preview")).await
    }

    /// Enters a space with an invite.
    ///
    /// # Errors
    ///
    /// `join_request_required` where a manager decides, with the space in `spaceId`.
    pub async fn join_space(&self, code: &str) -> Answer<Space> {
        let invite = JoinSpace {
            invite_code: Some(code.to_owned()),
        };
        self.ask(Method::POST, "/spaces/join", Some(&invite)).await
    }

    /// Asks the managers of a space to be let in.
    ///
    /// # Errors
    ///
    /// `join_request_pending` for whoever asked already, and `space_not_requestable`.
    pub async fn ask_to_join(&self, id: SpaceId, message: Option<String>) -> Answer<JoinRequest> {
        let path = format!("/spaces/{id}/request-join");
        self.ask(Method::POST, &path, Some(&AskToJoin { message }))
            .await
    }

    /// Who waits to be let in.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_SPACE`.
    pub async fn join_requests(&self, id: SpaceId) -> Answer<Vec<JoinRequest>> {
        let path = format!("/spaces/{id}/join-requests?status=pending");
        let answer: JoinRequests = self.get(&path).await?;
        Ok(answer.requests)
    }

    /// Lets somebody in, or not.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_SPACE`, and if somebody else decided already.
    pub async fn decide_join_request(
        &self,
        id: SpaceId,
        request: ItemId,
        action: Decision,
    ) -> Answer<()> {
        let path = format!("/spaces/{id}/join-requests/{request}");
        self.tell(Method::PATCH, &path, Some(&Decide { action }))
            .await
    }

    /// Leaves a space, or takes somebody else out of it.
    ///
    /// # Errors
    ///
    /// Refused for its owner, and without `KICK_MEMBERS` for others.
    pub async fn remove_member(&self, id: SpaceId, user: UserId) -> Answer<()> {
        let path = format!("/spaces/{id}/members/{user}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Changes the roles of somebody, or what they are called in a space.
    ///
    /// # Errors
    ///
    /// See `docs/systems/permissions.md`, "Hierarchy".
    pub async fn change_member(
        &self,
        id: SpaceId,
        user: UserId,
        change: &ChangeMember,
    ) -> Answer<Member> {
        let path = format!("/spaces/{id}/members/{user}");
        self.ask(Method::PATCH, &path, Some(change)).await
    }

    /// Makes a role, below all others.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_ROLES`, and with `role_name_taken`.
    pub async fn create_role(&self, id: SpaceId, role: &CreateRole) -> Answer<Role> {
        self.ask(Method::POST, &format!("/spaces/{id}/roles"), Some(role))
            .await
    }

    /// Changes a role.
    ///
    /// # Errors
    ///
    /// `role_permissions_conflict` if somebody else changed what it allows meanwhile, and
    /// see `docs/systems/permissions.md`, "Hierarchy".
    pub async fn change_role(
        &self,
        id: SpaceId,
        role: RoleId,
        change: &ChangeRole,
    ) -> Answer<Role> {
        let path = format!("/spaces/{id}/roles/{role}");
        self.ask(Method::PATCH, &path, Some(change)).await
    }

    /// Deletes a role.
    ///
    /// # Errors
    ///
    /// Refused for the role of a bot and the one everybody has, and see
    /// `docs/systems/permissions.md`, "Hierarchy".
    pub async fn delete_role(&self, id: SpaceId, role: RoleId) -> Answer<()> {
        let path = format!("/spaces/{id}/roles/{role}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Who may not come in.
    ///
    /// # Errors
    ///
    /// Refused without `BAN_MEMBERS`.
    pub async fn bans(&self, id: SpaceId) -> Answer<Vec<Ban>> {
        self.get(&format!("/spaces/{id}/bans")).await
    }

    /// Takes somebody out of a space for good.
    ///
    /// # Errors
    ///
    /// Refused without `BAN_MEMBERS`, and for whoever ranks above.
    pub async fn ban(&self, id: SpaceId, user: UserId, reason: Option<String>) -> Answer<()> {
        let ban = BanMember {
            user_id: Some(user.to_string()),
            reason,
        };
        self.tell(Method::POST, &format!("/spaces/{id}/bans"), Some(&ban))
            .await
    }

    /// Somebody may come in again.
    ///
    /// # Errors
    ///
    /// Refused without `BAN_MEMBERS`.
    pub async fn unban(&self, id: SpaceId, user: UserId) -> Answer<()> {
        let path = format!("/spaces/{id}/bans/{user}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Arranges the own spaces. The answer is how they are now: an arrangement that is
    /// older than the one there is changes nothing.
    ///
    /// # Errors
    ///
    /// `validation_failed` for a space one is not in any more.
    pub async fn arrange_spaces(&self, layout: &ChangeLayout) -> Answer<Layout> {
        self.ask(Method::PUT, "/users/@me/space-layout", Some(layout))
            .await
    }
}
