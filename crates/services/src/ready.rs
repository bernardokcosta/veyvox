//! What a new session starts from.

use std::collections::{BTreeMap, HashSet};

use veyvox_domain::{
    ids::{ConversationId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{
    Activity, ActivityKind, ErrorCode, ReadState, Ready, SpaceFolder, SpaceLayout, User,
};
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use crate::{
    App, Failure, Result,
    accounts::{ProfileRow, terms},
    dms::view::{load_dm, load_sidebar},
    hub::Session,
    messages::unread::{Counter, can_count},
    spaces::view::full_space,
};

impl App {
    /// Everything `session` needs to show the app.
    ///
    /// # Errors
    ///
    /// Fails if something cannot be read, or with `account_deleted`.
    pub async fn ready(&self, session: &Session) -> Result<Ready> {
        let app = self.clone();
        let (user_id, key) = (session.user_id, session.key.clone());

        self.store
            .read(move |connection| {
                let mut ready = app.load_ready(connection, user_id)?;
                ready.session = key;
                Ok(ready)
            })
            .await
    }

    fn load_ready(&self, connection: &Connection, user_id: UserId) -> Result<Ready> {
        let user = ProfileRow::load(connection, user_id)?
            .ok_or(ErrorCode::AccountDeleted)?
            .own_view(&self.presence);
        let is_admin = self.facts.is_admin(user_id);
        let mut counter = Counter::new(connection, user_id);

        let own_spaces = self.facts.spaces_of(user_id);
        let (voice, active_calls) = self.voice_for(user_id, &own_spaces);

        let mut spaces = Vec::new();
        for space in own_spaces {
            let Some(full) = full_space(connection, &self.presence, &space, user_id, is_admin)?
            else {
                continue;
            };
            for channel in &full.channels {
                if can_count(channel.my_permissions.unwrap_or(Permissions::empty())) {
                    counter.channel(&space, channel.id)?;
                }
            }
            spaces.push(full);
        }

        let mut dm_channels = Vec::new();
        for dm in self.facts.dms_of(user_id) {
            if dm.is_deleted || !dm.is_open_for(user_id) {
                continue;
            }
            counter.dm(dm.id)?;
            dm_channels.extend(load_dm(connection, &self.presence, &dm)?);
        }
        dm_channels.sort_unstable_by_key(|dm| dm.id);

        let mut activities = Activities {
            app: self,
            seen: HashSet::new(),
            found: BTreeMap::new(),
        };
        spaces
            .iter()
            .flat_map(|space| &space.members)
            .for_each(|member| activities.add(&member.user));
        dm_channels
            .iter()
            .flat_map(|dm| &dm.members)
            .for_each(|member| activities.add(member));
        for friend in self.facts.friends_of(user_id) {
            if let Some(friend) = ProfileRow::load(connection, friend)? {
                activities.add(&friend.view(&self.presence));
            }
        }

        let (space_layout, layout_updated_at) = load_layout(connection, user_id)?.unzip();
        let counts = counter.finish();
        Ok(Ready {
            session: None,
            user,
            spaces,
            dm_channels,
            folders: load_folders(connection, user_id)?,
            space_layout,
            layout_updated_at,
            sidebar_dms: load_sidebar(connection, user_id)?,
            read_states: load_read_states(connection, user_id)?,
            unread_counts: counts.messages,
            unread_mention_counts: counts.mentions,
            voice,
            active_calls,
            user_activities: activities.found,
            supports_poke: true,
            supports_games: true,
            supports_send_keys: true,
            terms: Some(terms::state(connection, user_id)?),
        })
    }
}

/// What the people somebody sees are doing.
struct Activities<'a> {
    app: &'a App,
    seen: HashSet<UserId>,
    found: BTreeMap<UserId, Vec<Activity>>,
}

impl App {
    /// What somebody is seen doing. Whoever does nothing special still has what they
    /// wrote as their status.
    pub(crate) fn shown_activities(&self, user: &User) -> Vec<Activity> {
        let mut activities = self.presence.activities(user.id);
        if activities.is_empty() {
            activities.extend(
                user.custom_status
                    .clone()
                    .filter(|status| !status.is_empty())
                    .map(custom_status),
            );
        }
        activities
    }
}

impl Activities<'_> {
    fn add(&mut self, user: &User) {
        if !self.seen.insert(user.id) {
            return;
        }

        let activities = self.app.shown_activities(user);
        if !activities.is_empty() {
            self.found.insert(user.id, activities);
        }
    }
}

const fn custom_status(name: String) -> Activity {
    Activity {
        kind: ActivityKind::Custom,
        name,
        details: None,
        state: None,
        timestamps: None,
        playback: None,
        assets: None,
        url: None,
    }
}

/// The folders somebody put their spaces in.
///
/// # Errors
///
/// Fails if they cannot be read.
pub fn load_folders(connection: &Connection, user_id: UserId) -> Result<Vec<SpaceFolder>> {
    let mut folders = connection
        .prepare_cached("SELECT id, name, color, position FROM space_folders WHERE user_id = ?1 ORDER BY position, id")?
        .query_map([user_id], |row| {
            Ok(SpaceFolder {
                id: row.get(0)?,
                user_id,
                name: row.get(1)?,
                color: row.get(2)?,
                position: row.get(3)?,
                space_ids: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    for folder in &mut folders {
        folder.space_ids = connection
            .prepare_cached(
                "SELECT space_id FROM space_folder_members WHERE folder_id = ?1 ORDER BY position",
            )?
            .query_map([folder.id], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
    }
    Ok(folders)
}

/// The order of somebody's sidebar and when they last changed it.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn load_layout(connection: &Connection, user_id: UserId) -> Result<Option<(SpaceLayout, i64)>> {
    let stored: Option<(String, i64)> = connection
        .prepare_cached("SELECT layout, updated_at FROM user_space_layout WHERE user_id = ?1")?
        .query_row([user_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;

    stored
        .map(|(layout, updated_at)| {
            serde_json::from_str(&layout)
                .map(|layout| (layout, updated_at))
                .map_err(|error| Failure::Broken(format!("the layout of an account: {error}")))
        })
        .transpose()
}

fn load_read_states(connection: &Connection, user_id: UserId) -> Result<Vec<ReadState>> {
    let states = connection
        .prepare_cached(
            "SELECT conversation_id, last_read_message_id FROM read_states WHERE user_id = ?1",
        )?
        .query_map([user_id], |row| {
            Ok(ReadState {
                channel_id: row.get::<_, ConversationId>(0)?,
                last_read_message_id: row.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(states)
}
