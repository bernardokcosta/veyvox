//! Asking somebody to be friends.

use veyvox_domain::ids::{ItemId, UserId};
use veyvox_protocol::{ErrorCode, Friend, FriendRequest, RequestStatus, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{Connection, OptionalExtension},
};

use super::are_friends;
use crate::{
    App, Failure, Result,
    accounts::{PROFILE_COLUMNS, PROFILE_WIDTH, ProfileRow},
    clock,
    hub::Audience,
};

/// A request nobody has answered yet.
struct Pending {
    from_id: UserId,
    to_id: UserId,
}

impl Pending {
    /// Whoever asked and whoever was asked, on all of their devices.
    fn both(&self) -> Audience {
        Audience::Users(vec![self.from_id, self.to_id])
    }
}

impl App {
    /// The requests somebody has sent or got and nobody has answered, oldest first.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn list_friend_requests(&self, user_id: UserId) -> Result<Vec<FriendRequest>> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let requests = connection
                    .prepare_cached(&format!(
                        "SELECT {PROFILE_COLUMNS}, requests.id, from_id, to_id, requests.created_at \
                         FROM friend_requests AS requests JOIN users ON users.id = iif(from_id = ?1, to_id, from_id) \
                         WHERE (from_id = ?1 OR to_id = ?1) AND status = 'pending' ORDER BY requests.id"
                    ))?
                    .query_map([user_id], |row| {
                        let request = FriendRequest {
                            id: row.get(PROFILE_WIDTH)?,
                            from_id: row.get(PROFILE_WIDTH + 1)?,
                            to_id: row.get(PROFILE_WIDTH + 2)?,
                            status: RequestStatus::Pending,
                            created_at: row.get(PROFILE_WIDTH + 3)?,
                            user: None,
                        };
                        Ok((ProfileRow::read(row, 0)?, request))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let view = |(other, request): (ProfileRow, FriendRequest)| FriendRequest {
                    user: Some(other.view(&app.presence)),
                    ..request
                };
                Ok::<_, Failure>(requests.into_iter().map(view).collect())
            })
            .await
    }

    /// Asks whoever has this name to be friends. The name has to be the whole one.
    ///
    /// # Errors
    ///
    /// Refuses with `username_required`, `user_not_found`, `cannot_friend_self`,
    /// `already_friends`, `friend_request_pending` whoever of the two asked, and for
    /// bots on either side.
    pub async fn request_friend(&self, user_id: UserId, username: &str) -> Result<ItemId> {
        let username = username.trim().to_lowercase();
        if username.is_empty() {
            return Err(ErrorCode::UsernameRequired.into());
        }
        if self.is_bot(user_id) {
            return Err(ErrorCode::BotsNativeOnly.into());
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                // An account can be deleted while its request is on the way.
                let own = ProfileRow::load(write, user_id)?
                    .filter(|own| !own.is_deleted())
                    .ok_or(ErrorCode::Unauthorized)?;
                let asked_id: UserId = write
                    .prepare_cached("SELECT id FROM users WHERE username = ?1 AND is_deleted = 0")?
                    .query_row([username], |row| row.get(0))
                    .optional()?
                    .ok_or(ErrorCode::UserNotFound)?;
                app.check_can_ask(write, user_id, asked_id)?;

                let id = app.ids.next(ItemId::new);
                let request = FriendRequest {
                    id,
                    from_id: user_id,
                    to_id: asked_id,
                    status: RequestStatus::Pending,
                    created_at: clock::now(),
                    user: None,
                };
                write.execute(
                    "INSERT INTO friend_requests (id, from_id, to_id, created_at) VALUES (?1, ?2, ?3, ?4)",
                    (id, user_id, asked_id, request.created_at),
                )?;

                let with = |user| FriendRequest {
                    user: Some(user),
                    ..request.clone()
                };
                let received = ServerEvent::FriendRequestReceived {
                    request: with(own.view(&app.presence)),
                };
                let sent = ServerEvent::FriendRequestSent {
                    request: with(app.profile(write, asked_id)?),
                };
                app.announce(write, Audience::User(asked_id), received);
                app.announce(write, Audience::User(user_id), sent);
                write.after_commit(move || app.push_friend_request(asked_id, user_id));
                Ok::<_, Failure>(id)
            })
            .await
    }

    fn check_can_ask(
        &self,
        connection: &Connection,
        user_id: UserId,
        asked_id: UserId,
    ) -> Result<()> {
        if asked_id == user_id {
            return Err(ErrorCode::CannotFriendSelf.into());
        }
        if self.is_bot(asked_id) {
            return Err(ErrorCode::BotsNoFriends.into());
        }
        if are_friends(connection, user_id, asked_id)? {
            return Err(ErrorCode::AlreadyFriends.into());
        }

        let is_pending: bool = connection
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM friend_requests WHERE status = 'pending' \
                 AND ((from_id = ?1 AND to_id = ?2) OR (from_id = ?2 AND to_id = ?1)))",
            )?
            .query_row((user_id, asked_id), |row| row.get(0))?;
        if is_pending {
            return Err(ErrorCode::FriendRequestPending.into());
        }
        Ok(())
    }

    /// Accepts or declines a request somebody got.
    ///
    /// # Errors
    ///
    /// Refuses with `friend_request_not_found`, `friend_request_not_recipient` or
    /// `friend_request_not_pending`, and with `validation_failed` an answer that is
    /// none.
    pub async fn answer_friend_request(
        &self,
        user_id: UserId,
        id: ItemId,
        answer: RequestStatus,
    ) -> Result<()> {
        if answer == RequestStatus::Pending {
            return Err(ErrorCode::ValidationFailed.into());
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                let request = load_pending(write, id, |request| {
                    if request.to_id == user_id {
                        Ok(())
                    } else {
                        Err(ErrorCode::FriendRequestNotRecipient)
                    }
                })?;

                if answer == RequestStatus::Accepted {
                    set_status(write, id, "accepted")?;
                    return app.make_friends(write, id, &request);
                }

                set_status(write, id, "declined")?;
                app.announce(
                    write,
                    request.both(),
                    ServerEvent::FriendRequestDeclined {
                        request_id: id,
                        user_id,
                    },
                );
                Ok(())
            })
            .await
    }

    fn make_friends(&self, write: &mut Write<'_>, id: ItemId, request: &Pending) -> Result<()> {
        let now = clock::now();
        write.execute(
            "INSERT INTO friends (user_id, friend_id, created_at) VALUES (?1, ?2, ?3)",
            (request.from_id, request.to_id, now),
        )?;
        self.facts
            .set_friends(write, request.from_id, request.to_id, true);

        let (asker, accepter) = (
            self.profile(write, request.from_id)?,
            self.profile(write, request.to_id)?,
        );
        for (told, friend) in [(request.from_id, &accepter), (request.to_id, &asker)] {
            self.announce(
                write,
                Audience::User(told),
                ServerEvent::FriendRequestAccepted {
                    friend: Friend::new(friend.clone(), now),
                    request_id: id,
                },
            );
        }
        self.exchange_presence(write, asker, accepter);
        Ok(())
    }

    /// Takes back a request somebody sent.
    ///
    /// # Errors
    ///
    /// Refuses with `friend_request_not_found`, `friend_request_not_sender` or
    /// `friend_request_not_pending`.
    pub async fn cancel_friend_request(&self, user_id: UserId, id: ItemId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let request = load_pending(write, id, |request| {
                    if request.from_id == user_id {
                        Ok(())
                    } else {
                        Err(ErrorCode::FriendRequestNotSender)
                    }
                })?;

                write.execute("DELETE FROM friend_requests WHERE id = ?1", [id])?;
                app.announce(
                    write,
                    request.both(),
                    ServerEvent::FriendRequestCancelled {
                        request_id: id,
                        user_id,
                    },
                );
                Ok::<_, Failure>(())
            })
            .await
    }

    fn is_bot(&self, user_id: UserId) -> bool {
        self.facts
            .account(user_id)
            .is_some_and(|account| account.is_bot)
    }

    fn profile(&self, connection: &Connection, user_id: UserId) -> Result<veyvox_protocol::User> {
        let profile = ProfileRow::load(connection, user_id)?.ok_or(ErrorCode::UserNotFound)?;
        Ok(profile.view(&self.presence))
    }
}

/// A request that nobody has answered, if `is_theirs` lets whoever asks have it.
fn load_pending(
    connection: &Connection,
    id: ItemId,
    is_theirs: impl FnOnce(&Pending) -> Result<(), ErrorCode>,
) -> Result<Pending> {
    let (request, status): (Pending, String) = connection
        .prepare_cached("SELECT from_id, to_id, status FROM friend_requests WHERE id = ?1")?
        .query_row([id], |row| {
            let request = Pending {
                from_id: row.get(0)?,
                to_id: row.get(1)?,
            };
            Ok((request, row.get(2)?))
        })
        .optional()?
        .ok_or(ErrorCode::FriendRequestNotFound)?;

    is_theirs(&request)?;
    if status != "pending" {
        return Err(ErrorCode::FriendRequestNotPending.into());
    }
    Ok(request)
}

fn set_status(write: &Write<'_>, id: ItemId, status: &str) -> Result<()> {
    write.execute(
        "UPDATE friend_requests SET status = ?2 WHERE id = ?1",
        (id, status),
    )?;
    Ok(())
}
