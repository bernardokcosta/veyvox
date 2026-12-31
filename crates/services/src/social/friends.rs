//! The friends somebody has.

use veyvox_domain::ids::UserId;
use veyvox_protocol::{ErrorCode, Friend, ServerEvent, Status, User};
use veyvox_store::{StoreError, Write};

use crate::{
    App, Failure, Result,
    accounts::{PROFILE_COLUMNS, PROFILE_WIDTH, ProfileRow},
    hub::Audience,
};

impl App {
    /// Somebody's friends, in the order they became some.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn list_friends(&self, user_id: UserId) -> Result<Vec<Friend>> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let friends = connection
                    .prepare_cached(&format!(
                        "SELECT {PROFILE_COLUMNS}, friends.created_at FROM friends \
                         JOIN users ON users.id = iif(user_id = ?1, friend_id, user_id) \
                         WHERE user_id = ?1 OR friend_id = ?1 ORDER BY friends.created_at, users.id"
                    ))?
                    .query_map([user_id], |row| {
                        Ok((ProfileRow::read(row, 0)?, row.get(PROFILE_WIDTH)?))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let view = |(friend, added_at): (ProfileRow, i64)| {
                    Friend::new(friend.view(&app.presence), added_at)
                };
                Ok::<_, Failure>(friends.into_iter().map(view).collect())
            })
            .await
    }

    /// Ends a friendship, which either of the two can.
    ///
    /// # Errors
    ///
    /// Refuses with `not_friends`.
    pub async fn remove_friend(&self, user_id: UserId, friend_id: UserId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let removed = write
                    .execute(
                        "DELETE FROM friends WHERE (user_id = ?1 AND friend_id = ?2) OR (user_id = ?2 AND friend_id = ?1)",
                        (user_id, friend_id),
                    )
                    .map_err(StoreError::from)?;
                if removed == 0 {
                    return Err(Failure::from(ErrorCode::NotFriends));
                }

                app.facts.set_friends(write, user_id, friend_id, false);
                for (told, other) in [(friend_id, user_id), (user_id, friend_id)] {
                    app.announce(
                        write,
                        Audience::User(told),
                        ServerEvent::FriendRemoved { user_id: other },
                    );
                }
                Ok(())
            })
            .await
    }

    /// Shows two new friends how the other one appears. Otherwise they would learn it
    /// with the next change only.
    pub(super) fn exchange_presence(&self, write: &mut Write<'_>, one: User, other: User) {
        let app = self.clone();
        write.after_commit(move || {
            app.show_presence(&one, other.id);
            app.show_presence(&other, one.id);
        });
    }

    fn show_presence(&self, shown: &User, reader: UserId) {
        let status = self.presence.status(shown.id);
        let activities = if status == Status::Offline {
            Vec::new()
        } else {
            self.shown_activities(shown)
        };

        self.hub.tell(
            reader,
            &ServerEvent::PresenceUpdate {
                user_id: shown.id,
                status,
                activities: Some(activities),
            },
        );
    }
}
