//! The order of the channels and categories of a space.

use std::collections::HashSet;

use serde::Deserialize;
use veyvox_domain::{
    ids::{CategoryId, ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{Category, ErrorCode, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{Connection, types::FromSql},
};

use super::{text, visibility::channels_for};
use crate::{
    App, Refusal, Result,
    hub::Audience,
    spaces::view::{load_categories, load_channels},
};

/// `PATCH /spaces/{id}/channel-layout`.
#[derive(Debug, Clone, Default, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct NewLayout {
    pub channels: Option<Vec<ChannelPlace>>,
    pub categories: Option<Vec<CategoryPlace>>,
}

/// Where a channel goes.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChannelPlace {
    pub id: ConversationId,
    pub position: i64,
    pub category_id: Option<CategoryId>,
}

/// Where a category goes.
#[derive(Debug, Clone, Copy, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct CategoryPlace {
    pub id: CategoryId,
    pub position: i64,
}

impl App {
    /// Puts channels and categories in another order, all at once or not at all.
    ///
    /// # Errors
    ///
    /// Refuses with `layout_arrays_required`, without the permission, and places or
    /// ids that are not all right.
    pub async fn change_layout(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        layout: NewLayout,
    ) -> Result<()> {
        self.space_with(user_id, space_id, Permissions::MANAGE_CHANNELS)?;
        let (Some(channels), Some(categories)) = (layout.channels, layout.categories) else {
            return Err(ErrorCode::LayoutArraysRequired.into());
        };

        let app = self.clone();
        self.store
            .write(move |write| {
                app.space_with(user_id, space_id, Permissions::MANAGE_CHANNELS)?;
                check(write, space_id, &channels, &categories)?;

                let mut place = write.prepare_cached(
                    "UPDATE channels SET position = ?2, category_id = ?3 WHERE id = ?1",
                )?;
                for channel in &channels {
                    place.execute((channel.id, channel.position, channel.category_id))?;
                }
                drop(place);

                let mut place = write
                    .prepare_cached("UPDATE channel_categories SET position = ?2 WHERE id = ?1")?;
                for category in &categories {
                    place.execute((category.id, category.position))?;
                }
                drop(place);

                app.refresh_layout(write, space_id)
            })
            .await
    }

    /// Brings the facts about a space up to date, and shows everybody in it the
    /// channels they see now, in their places.
    pub(super) fn refresh_layout(&self, write: &mut Write<'_>, space_id: SpaceId) -> Result<()> {
        let Some(space) = self.facts.space(space_id) else {
            return Err(ErrorCode::SpaceNotFound.into());
        };
        let mut channels = load_channels(write, &space)?;
        let mut categories = load_categories(write, &space)?;

        self.refresh_and_tell(write, space_id, move |app, _, after| {
            for channel in &mut channels {
                channel.is_private = after.is_private(channel.id);
            }
            for Category { id, is_private, .. } in &mut categories {
                *is_private = after.is_private_category(*id);
            }

            app.hub.publish_each(&Audience::Space(space_id), |user_id| {
                let is_admin = app.facts.is_admin(user_id);
                Some(ServerEvent::ChannelLayoutUpdated {
                    space_id,
                    channels: channels_for(&channels, after, user_id, is_admin),
                    categories: categories.clone(),
                })
            });
        })
    }
}

fn check(
    connection: &Connection,
    space_id: SpaceId,
    channels: &[ChannelPlace],
    categories: &[CategoryPlace],
) -> Result<()> {
    let known: HashSet<ConversationId> = ids(
        connection,
        "SELECT id FROM channels WHERE space_id = ?1",
        space_id,
    )?;
    for channel in channels {
        if !known.contains(&channel.id) {
            return Err(Refusal::new(ErrorCode::ChannelNotInSpace)
                .with("id", channel.id.to_string())
                .into());
        }
        text::position(channel.position)?;
    }

    let known: HashSet<CategoryId> = ids(
        connection,
        "SELECT id FROM channel_categories WHERE space_id = ?1",
        space_id,
    )?;
    let named = categories
        .iter()
        .map(|category| category.id)
        .chain(channels.iter().filter_map(|channel| channel.category_id));
    for id in named {
        if !known.contains(&id) {
            return Err(Refusal::new(ErrorCode::CategoryNotInSpace)
                .with("id", id.to_string())
                .into());
        }
    }
    for category in categories {
        text::position(category.position)?;
    }
    Ok(())
}

fn ids<Id: FromSql + Eq + std::hash::Hash>(
    connection: &Connection,
    sql: &str,
    space_id: SpaceId,
) -> Result<HashSet<Id>> {
    let ids = connection
        .prepare_cached(sql)?
        .query_map([space_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(ids)
}
