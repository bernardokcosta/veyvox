//! Who is there and what they are doing. Kept in memory only: after a restart
//! nobody is there until they connect.

use std::{collections::HashMap, sync::Arc, time::Duration};

use parking_lot::RwLock;
use tokio::time::sleep;
use veyvox_domain::ids::UserId;
use veyvox_protocol::{Activity, ActivityPlayback, ErrorCode, ServerEvent, Status};
use veyvox_store::StoreError;

use crate::{
    App, Failure, Result, clock,
    hub::{Audience, RESUME_TIME, Session},
};

mod activities;

/// How long somebody still appears to be there after their last connection broke.
const OFFLINE_DELAY: Duration = Duration::from_secs(5);
/// Changes of activity come at most this often.
const ACTIVITY_INTERVAL_MS: i64 = 3000;

/// What is known about the people who are there.
#[derive(Default)]
pub struct Presence(RwLock<HashMap<UserId, Appearance>>);

#[derive(Debug, Clone, Default)]
struct Appearance {
    status: Status,
    activities: Vec<Activity>,
    /// When `activities` came in, to tell how far a song is by now.
    observed_at: i64,
    /// The session that reported them. They go when it does.
    reported_by: Option<u64>,
    changed_at: i64,
}

impl Presence {
    /// How somebody appears.
    #[must_use]
    pub fn status(&self, user_id: UserId) -> Status {
        self.0
            .read()
            .get(&user_id)
            .map_or(Status::Offline, |appearance| appearance.status)
    }

    /// What somebody is doing, with songs as far as they are by now.
    #[must_use]
    pub fn activities(&self, user_id: UserId) -> Vec<Activity> {
        let appearances = self.0.read();
        let Some(appearance) = appearances.get(&user_id) else {
            return Vec::new();
        };

        let elapsed = (clock::now() - appearance.observed_at).max(0);
        appearance
            .activities
            .iter()
            .cloned()
            .map(|activity| advance(activity, elapsed))
            .collect()
    }

    fn update(&self, user_id: UserId, status: Status) -> Vec<Activity> {
        let mut appearances = self.0.write();
        let appearance = appearances.entry(user_id).or_default();
        appearance.status = status;
        appearance.activities.clone()
    }
}

fn advance(activity: Activity, elapsed_ms: i64) -> Activity {
    let playback = activity.playback.map(
        |ActivityPlayback {
             position_ms,
             duration_ms,
         }| ActivityPlayback {
            position_ms: (position_ms + elapsed_ms).min(duration_ms.unwrap_or(i64::MAX)),
            duration_ms,
        },
    );
    Activity {
        playback,
        ..activity
    }
}

/// What an account chose to be seen as and doing.
struct Chosen {
    status: Status,
    /// A bot has an activity while it is connected, which its owner sets.
    bot_activity: Option<Activity>,
}

impl App {
    /// Somebody connected: from now on they are there.
    ///
    /// # Errors
    ///
    /// Fails if their settings cannot be read.
    pub async fn appear(&self, user_id: UserId) -> Result<Status> {
        let chosen = self
            .store
            .read(move |connection| {
                let (status, activity): (String, Option<String>) = connection.query_row(
                    "SELECT chosen_status, bot_activity FROM users WHERE id = ?1",
                    [user_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                Ok::<_, StoreError>(Chosen {
                    status: parse_chosen(&status).unwrap_or(Status::Online),
                    bot_activity: activity
                        .and_then(|activity| serde_json::from_str(&activity).ok()),
                })
            })
            .await?;

        let mut activities = self.presence.update(user_id, chosen.status);
        if let Some(activity) = chosen.bot_activity {
            activities = vec![activity];
            self.replace_activities(user_id, activities.clone(), None);
        }
        self.announce_presence(user_id, chosen.status, Some(activities));
        Ok(chosen.status)
    }

    /// Somebody resumed a session. They are announced only if they seemed to be gone.
    pub fn came_back(&self, user_id: UserId) {
        if self.presence.status(user_id) == Status::Offline {
            let app = self.clone();
            tokio::spawn(async move {
                if let Err(failure) = app.appear(user_id).await {
                    tracing::error!(%failure, "a status cannot be read");
                }
            });
        }
    }

    /// A connection of a session broke. What depends on it ends after its time,
    /// unless somebody comes back.
    pub fn connection_lost(&self, session: Arc<Session>, connection: u64) {
        if !self.hub.disconnect(&session, connection) {
            return;
        }

        let app = self.clone();
        tokio::spawn(async move {
            let user_id = session.user_id;
            sleep(OFFLINE_DELAY).await;
            app.forget_activities_of(&session, connection);
            if !app.hub.is_connected(user_id) {
                app.disappear(user_id);
            }
            // A bot that cannot resume does not get its seats back either.
            if session.key.is_none() {
                app.end_voice_of(&session, true);
            }

            sleep(RESUME_TIME.saturating_sub(OFFLINE_DELAY)).await;
            if app.hub.abandon(&session, connection) {
                app.end_voice_of(&session, false);
            }
        });
    }

    /// Nobody sees them as there any more.
    fn disappear(&self, user_id: UserId) {
        if self.presence.0.write().remove(&user_id).is_some() {
            self.announce_presence(user_id, Status::Offline, Some(Vec::new()));
        }
    }

    fn forget_activities_of(&self, session: &Session, connection: u64) {
        if !session.is_waiting(connection) {
            return;
        }

        let status = {
            let mut appearances = self.presence.0.write();
            let Some(appearance) = appearances.get_mut(&session.user_id) else {
                return;
            };
            if appearance.reported_by != Some(session.id) {
                return;
            }
            appearance.reported_by = None;
            appearance.activities.clear();
            appearance.status
        };
        self.announce_presence(session.user_id, status, Some(Vec::new()));
    }

    /// Stores the status somebody chose, and shows it if they are there.
    ///
    /// # Errors
    ///
    /// Refuses `offline` with `status_invalid`: that is not chosen.
    pub async fn choose_status(&self, user_id: UserId, status: Status) -> Result<()> {
        let name = match status {
            Status::Online => "online",
            Status::Idle => "idle",
            Status::Dnd => "dnd",
            Status::Offline => return Err(ErrorCode::StatusInvalid.into()),
        };
        self.store
            .write(move |write| {
                write.execute(
                    "UPDATE users SET chosen_status = ?2 WHERE id = ?1",
                    (user_id, name),
                )?;
                Ok::<_, Failure>(())
            })
            .await?;

        if self.hub.has_session(user_id) {
            self.presence.update(user_id, status);
            self.announce_presence(user_id, status, None);
        }
        Ok(())
    }

    /// Shows what a client says somebody is doing. Ignored if it comes too fast,
    /// makes no sense, or if they do not want it shown.
    ///
    /// # Errors
    ///
    /// Fails if their settings cannot be read.
    pub async fn report_activities(
        &self,
        session: &Session,
        reported: &[serde_json::Value],
    ) -> Result<()> {
        let user_id = session.user_id;
        let Some(activities) = activities::parse(reported) else {
            return Ok(());
        };
        let shows = self
            .store
            .read(move |connection| {
                Ok::<_, StoreError>(connection.query_row(
                    "SELECT show_activity FROM users WHERE id = ?1",
                    [user_id],
                    |row| row.get::<_, bool>(0),
                )?)
            })
            .await?;
        if !shows || !self.may_change_activities(user_id, activities.len()) {
            return Ok(());
        }

        self.replace_activities(user_id, activities.clone(), Some(session.id));
        self.announce_presence(user_id, self.presence.status(user_id), Some(activities));
        Ok(())
    }

    /// Shows, or stops showing, an activity that no session reported.
    pub fn set_activities(&self, user_id: UserId, activities: Vec<Activity>) {
        if self.hub.has_session(user_id) {
            self.replace_activities(user_id, activities.clone(), None);
            self.announce_presence(user_id, self.presence.status(user_id), Some(activities));
        }
    }

    /// Stopping is always allowed: otherwise a song paused right after it began would
    /// seem to go on.
    fn may_change_activities(&self, user_id: UserId, count: usize) -> bool {
        let now = clock::now();
        let mut appearances = self.presence.0.write();
        let appearance = appearances.entry(user_id).or_default();
        let may = count < appearance.activities.len()
            || now - appearance.changed_at >= ACTIVITY_INTERVAL_MS;
        if may {
            appearance.changed_at = now;
        }
        may
    }

    fn replace_activities(
        &self,
        user_id: UserId,
        activities: Vec<Activity>,
        reported_by: Option<u64>,
    ) {
        let mut appearances = self.presence.0.write();
        let appearance = appearances.entry(user_id).or_default();
        appearance.activities = activities;
        appearance.observed_at = clock::now();
        appearance.reported_by = reported_by;
    }

    fn announce_presence(
        &self,
        user_id: UserId,
        status: Status,
        activities: Option<Vec<Activity>>,
    ) {
        self.hub.publish(
            &Audience::AcquaintancesOf(user_id),
            &ServerEvent::PresenceUpdate {
                user_id,
                status,
                activities,
            },
        );
    }
}

/// A status as it is stored.
fn parse_chosen(stored: &str) -> Option<Status> {
    match stored {
        "online" => Some(Status::Online),
        "idle" => Some(Status::Idle),
        "dnd" => Some(Status::Dnd),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(position_ms: i64, duration_ms: Option<i64>) -> Activity {
        Activity {
            kind: veyvox_protocol::ActivityKind::Listening,
            name: "a song".to_owned(),
            details: None,
            state: None,
            timestamps: None,
            playback: Some(ActivityPlayback {
                position_ms,
                duration_ms,
            }),
            assets: None,
            url: None,
        }
    }

    #[test]
    fn a_song_goes_on_while_nobody_reports_and_stops_at_its_end() {
        assert_eq!(advance(song(1000, None), 500), song(1500, None));
        assert_eq!(advance(song(1000, Some(1200)), 500), song(1200, Some(1200)));
    }
}
