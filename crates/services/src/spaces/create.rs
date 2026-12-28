//! Creating a space, and opening one.

use serde::Deserialize;
use veyvox_domain::{
    ids::{CategoryId, ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, FullSpace, Patch, Space, Visibility};
use veyvox_store::{Write, rusqlite::params};

use super::{
    names::{description, space_name},
    settings::ChangeSpace,
    view::{full_space, load_space},
};
use crate::{
    App, Failure, Result,
    accounts::{AVATAR_COLORS, tokens::to_hex},
    clock,
};

/// `POST /spaces`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct CreateSpace {
    #[serde(default)]
    pub name: String,
    pub icon: Option<String>,
    pub banner: Option<String>,
    pub avatar_color: Option<String>,
    #[serde(default)]
    pub visibility: Visibility,
    pub description: Option<String>,
}

/// The ids of what a new space has.
struct NewIds {
    space: SpaceId,
    categories: [CategoryId; 2],
    channels: [ConversationId; 2],
}

impl App {
    /// Creates a space with a text and a voice channel, owned by whoever asks.
    ///
    /// # Errors
    ///
    /// Refuses a missing or long name, pictures that are not their own, and while
    /// creating spaces is closed anybody but an admin.
    pub async fn create_space(&self, user_id: UserId, request: CreateSpace) -> Result<Space> {
        if request.name.is_empty() {
            return Err(ErrorCode::SpaceNameRequired.into());
        }
        let name = space_name(&request.name)?;
        let pictures = ChangeSpace {
            icon: request.icon.clone().map_or(Patch::Keep, Patch::Set),
            banner: request.banner.clone().map_or(Patch::Keep, Patch::Set),
            ..ChangeSpace::default()
        };

        let app = self.clone();
        self.store
            .write(move |write| {
                let is_open: bool = write.query_row(
                    "SELECT space_creation_open FROM instance_settings",
                    [],
                    |row| row.get(0),
                )?;
                if !is_open && !app.facts.is_admin(user_id) {
                    return Err(ErrorCode::SpaceCreationDisabled.into());
                }

                let ids = NewIds {
                    space: app.ids.next(SpaceId::new),
                    categories: [app.ids.next(CategoryId::new), app.ids.next(CategoryId::new)],
                    channels: [
                        app.ids.next(ConversationId::new),
                        app.ids.next(ConversationId::new),
                    ],
                };
                insert(write, &ids, user_id, &name, &request)?;
                app.change_pictures(write, user_id, ids.space, &pictures)?;
                app.facts.refresh_space(write, ids.space)?;
                load_space(write, ids.space)?.ok_or_else(|| ErrorCode::SpaceCreateFailed.into())
            })
            .await
    }

    /// The spaces somebody is in.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn list_spaces(&self, user_id: UserId) -> Result<Vec<Space>> {
        let spaces = self.facts.spaces_of(user_id);
        self.store
            .read(move |connection| {
                spaces
                    .iter()
                    .filter_map(|space| load_space(connection, space.id).transpose())
                    .collect()
            })
            .await
    }

    /// A space with everything in it, for one of its members.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found` or `not_space_member`.
    pub async fn open_space(&self, user_id: UserId, space_id: SpaceId) -> Result<FullSpace> {
        let space = self.space_for(user_id, space_id)?;
        let app = self.clone();
        self.store
            .read(move |connection| {
                let is_admin = app.facts.is_admin(user_id);
                full_space(connection, &app.presence, &space, user_id, is_admin)?
                    .ok_or_else(|| Failure::from(ErrorCode::SpaceNotFound))
            })
            .await
    }
}

fn insert(
    write: &Write<'_>,
    ids: &NewIds,
    owner_id: UserId,
    name: &str,
    request: &CreateSpace,
) -> Result<()> {
    let now = clock::now();
    let description = request.description.as_deref().and_then(description);
    let color = request
        .avatar_color
        .as_deref()
        .filter(|color| AVATAR_COLORS.contains(color))
        .or_else(|| {
            AVATAR_COLORS
                .get(rand::random_range(0..AVATAR_COLORS.len()))
                .copied()
        });

    write.execute(
        "INSERT INTO spaces (id, name, avatar_color, owner_id, invite_code, visibility, description, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![ids.space, name, color, owner_id, new_invite_code(), stored(request.visibility), description, now],
    )?;
    write.execute(
        "INSERT INTO space_members (space_id, user_id, joined_at) VALUES (?1, ?2, ?3)",
        (ids.space, owner_id, now),
    )?;
    write.execute(
        "INSERT INTO roles (id, space_id, name, color, position, permissions, created_at) \
         VALUES (?1, ?2, '@everyone', '#b9bbbe', 0, ?3, ?4)",
        params![
            ids.space.everyone_role(),
            ids.space,
            Permissions::DEFAULT_EVERYONE,
            now
        ],
    )?;

    let kinds = [
        ("text-channels", "general", "text"),
        ("voice-channels", "voice", "voice"),
    ];
    let rows = kinds
        .into_iter()
        .zip(ids.categories)
        .zip(ids.channels)
        .zip(0_i64..);
    for ((((category_name, channel_name, kind), category_id), channel_id), position) in rows {
        write.execute(
            "INSERT INTO channel_categories (id, space_id, name, position, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![category_id, ids.space, category_name, position, now],
        )?;
        write.execute(
            "INSERT INTO conversations (id, kind) VALUES (?1, 'channel')",
            [channel_id],
        )?;
        write.execute(
            "INSERT INTO channels (id, space_id, category_id, name, type, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![channel_id, ids.space, category_id, channel_name, kind, now],
        )?;
    }
    Ok(())
}

/// A code to join a space with.
#[must_use]
pub fn new_invite_code() -> String {
    to_hex(&rand::random::<[u8; 4]>())
}

/// A visibility as it is stored.
#[must_use]
pub const fn stored(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Public => "public",
        Visibility::Request => "request",
        Visibility::Private => "private",
    }
}
