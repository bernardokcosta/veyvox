//! Asking to join a space, and what its managers answer.

use serde::{Deserialize, Serialize};
use veyvox_domain::{
    ids::{ItemId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, JoinRequest, RequestStatus, ServerEvent, User, Visibility};
use veyvox_store::{
    Write,
    rusqlite::{self, Connection, OptionalExtension, Row, params},
};

use super::{
    access::existing,
    bans::is_banned,
    invites::is_member,
    names::{invalid, shortened},
    view::{full_space, load_space},
};
use crate::{App, Failure, Result, accounts::ProfileRow, clock, facts::Space, hub::Audience};

const MESSAGE_MAX: usize = 500;

/// `POST /spaces/:id/request-join`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct AskToJoin {
    /// What they want to say to the managers.
    pub message: Option<String>,
}

/// `PATCH /spaces/:id/join-requests/:id`.
#[derive(Debug, Clone, Copy, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Decide {
    pub action: Decision,
}

/// What a manager answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Decision {
    Accept,
    Decline,
}

/// `{"requests":[…]}`.
#[derive(Debug, Clone, Serialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct JoinRequests {
    pub requests: Vec<JoinRequest>,
}

const SELECT: &str = "SELECT id, space_id, user_id, message, status, decided_by, created_at, decided_at \
    FROM join_requests";

impl App {
    /// Asks to join a space and tells its managers.
    ///
    /// # Errors
    ///
    /// Refuses if the space is not joined by request, and somebody who is banned, in it
    /// already, or waiting for an answer.
    pub async fn ask_to_join(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        request: AskToJoin,
    ) -> Result<JoinRequest> {
        let message = request
            .message
            .and_then(|text| shortened(&text, MESSAGE_MAX));

        let app = self.clone();
        self.store
            .write(move |write| {
                let space = load_space(write, space_id)?.ok_or(ErrorCode::SpaceNotFound)?;
                if space.visibility != Visibility::Request {
                    return Err(ErrorCode::SpaceNotRequestable.into());
                }
                if is_banned(write, space_id, user_id)? {
                    return Err(ErrorCode::UserBanned.into());
                }
                if is_member(write, space_id, user_id)? {
                    return Err(ErrorCode::AlreadyMember.into());
                }
                if has_pending(write, space_id, user_id)? {
                    return Err(ErrorCode::JoinRequestPending.into());
                }
                app.join_requests.take(user_id)?;

                let id = app.ids.next(ItemId::new);
                write.execute(
                    "INSERT INTO join_requests (id, space_id, user_id, message, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, space_id, user_id, message, clock::now()],
                )?;
                let mut request = load(write, space_id, id)?;
                request.user = app.view_of(write, user_id)?;

                let managers = app.managers_of(&existing(write, space_id)?);
                let event = ServerEvent::JoinRequestReceived { request: request.clone() };
                app.announce(write, Audience::Users(managers), event);
                Ok::<_, Failure>(request)
            })
            .await
    }

    /// The requests to join a space, oldest first, with who asks. Those waiting for an
    /// answer, if no `status` is given.
    ///
    /// # Errors
    ///
    /// Refuses without `MANAGE_SPACE`.
    pub async fn list_join_requests(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        status: Option<&str>,
    ) -> Result<JoinRequests> {
        self.space_with(user_id, space_id, Permissions::MANAGE_SPACE)?;
        let status = parse_status(status)?.unwrap_or(RequestStatus::Pending);

        let app = self.clone();
        self.store
            .read(move |connection| {
                let mut requests = connection
                    .prepare_cached(&format!(
                        "{SELECT} WHERE space_id = ?1 AND status = ?2 ORDER BY id"
                    ))?
                    .query_map((space_id, stored(status)), read)?
                    .collect::<Result<Vec<_>, _>>()?;
                for request in &mut requests {
                    request.user = app.view_of(connection, request.user_id)?;
                }
                Ok(JoinRequests { requests })
            })
            .await
    }

    /// What somebody asked to join, oldest first.
    ///
    /// # Errors
    ///
    /// Refuses a status there is not.
    pub async fn own_join_requests(
        &self,
        user_id: UserId,
        status: Option<&str>,
    ) -> Result<JoinRequests> {
        let status = parse_status(status)?.map(stored);
        self.store
            .read(move |connection| {
                let requests = connection
                    .prepare_cached(&format!(
                        "{SELECT} WHERE user_id = ?1 AND (?2 IS NULL OR status = ?2) ORDER BY id"
                    ))?
                    .query_map((user_id, status), read)?
                    .collect::<Result<_, _>>()?;
                Ok(JoinRequests { requests })
            })
            .await
    }

    /// Lets somebody in who asked, or does not, and tells them.
    ///
    /// # Errors
    ///
    /// Refuses without `MANAGE_SPACE`, and a request that is of another space or was
    /// answered already.
    pub async fn decide_join_request(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        id: ItemId,
        decision: Decision,
    ) -> Result<JoinRequest> {
        let app = self.clone();
        self.store
            .write(move |write| {
                app.space_in(write, user_id, space_id, Permissions::MANAGE_SPACE)?;
                if load(write, space_id, id)?.status != RequestStatus::Pending {
                    return Err(ErrorCode::JoinRequestDecided.into());
                }

                let status = match decision {
                    Decision::Accept => RequestStatus::Accepted,
                    Decision::Decline => RequestStatus::Declined,
                };
                write.execute(
                    "UPDATE join_requests SET status = ?2, decided_by = ?3, decided_at = ?4 WHERE id = ?1",
                    params![id, stored(status), user_id, clock::now()],
                )?;
                let mut request = load(write, space_id, id)?;

                match decision {
                    Decision::Accept => {
                        request.user = app.view_of(write, request.user_id)?;
                        app.let_in(write, &request)?;
                    }
                    Decision::Decline => {
                        let event = ServerEvent::JoinRequestDeclined { request: request.clone() };
                        app.announce(write, Audience::User(request.user_id), event);
                    }
                }
                Ok::<_, Failure>(request)
            })
            .await
    }

    /// Puts whoever asked into the space and gives them all of it. They may have come in
    /// another way while they waited: then only the request is over.
    fn let_in(&self, write: &mut Write<'_>, request: &JoinRequest) -> Result<()> {
        if is_member(write, request.space_id, request.user_id)? {
            return Ok(());
        }
        self.add_member(write, request.space_id, request.user_id)?;

        let space = existing(write, request.space_id)?;
        let is_admin = self.facts.is_admin(request.user_id);
        let full = full_space(write, &self.presence, &space, request.user_id, is_admin)?
            .ok_or(ErrorCode::SpaceNotFound)?;
        let event = ServerEvent::JoinRequestAccepted {
            request: request.clone(),
            space: Box::new(full),
        };
        self.announce(write, Audience::User(request.user_id), event);
        Ok(())
    }

    /// Whoever in the space can answer a request.
    fn managers_of(&self, space: &Space) -> Vec<UserId> {
        space
            .members
            .keys()
            .copied()
            .filter(|user_id| {
                self.permissions_of(space, *user_id)
                    .allows(Permissions::MANAGE_SPACE)
            })
            .collect()
    }

    fn view_of(&self, connection: &Connection, user_id: UserId) -> Result<Option<User>> {
        Ok(ProfileRow::load(connection, user_id)?.map(|profile| profile.view(&self.presence)))
    }
}

/// Whether somebody waits for an answer.
pub(super) fn has_pending(
    connection: &Connection,
    space_id: SpaceId,
    user_id: UserId,
) -> Result<bool> {
    let is_waiting = connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM join_requests WHERE user_id = ?2 AND space_id = ?1 AND status = 'pending')",
        )?
        .query_row((space_id, user_id), |row| row.get(0))?;
    Ok(is_waiting)
}

fn load(connection: &Connection, space_id: SpaceId, id: ItemId) -> Result<JoinRequest> {
    connection
        .prepare_cached(&format!("{SELECT} WHERE id = ?1 AND space_id = ?2"))?
        .query_row((id, space_id), read)
        .optional()?
        .ok_or_else(|| ErrorCode::JoinRequestNotFound.into())
}

fn read(row: &Row<'_>) -> rusqlite::Result<JoinRequest> {
    Ok(JoinRequest {
        id: row.get(0)?,
        space_id: row.get(1)?,
        user_id: row.get(2)?,
        message: row.get(3)?,
        status: match row.get_ref(4)?.as_str()? {
            "accepted" => RequestStatus::Accepted,
            "declined" => RequestStatus::Declined,
            _ => RequestStatus::Pending,
        },
        decided_by: row.get(5)?,
        created_at: row.get(6)?,
        decided_at: row.get(7)?,
        user: None,
    })
}

const fn stored(status: RequestStatus) -> &'static str {
    match status {
        RequestStatus::Pending => "pending",
        RequestStatus::Accepted => "accepted",
        RequestStatus::Declined => "declined",
    }
}

fn parse_status(status: Option<&str>) -> Result<Option<RequestStatus>> {
    status
        .map(|status| match status {
            "pending" => Ok(RequestStatus::Pending),
            "accepted" => Ok(RequestStatus::Accepted),
            "declined" => Ok(RequestStatus::Declined),
            _ => Err(invalid("status")),
        })
        .transpose()
}
