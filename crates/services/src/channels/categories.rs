//! Making, changing and deleting a category.

use serde::Deserialize;
use veyvox_domain::{
    ids::{CategoryId, ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{Category, ErrorCode, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{Connection, OptionalExtension, params},
};

use super::text;
use crate::{App, Failure, Result, clock, facts::Space, hub::Audience};

/// `POST /spaces/{id}/categories`.
#[derive(Debug, Clone, Default, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct CreateCategory {
    #[serde(default)]
    pub name: String,
}

/// `PATCH /categories/{id}`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct EditCategory {
    pub name: Option<String>,
    pub position: Option<i64>,
}

impl App {
    /// Makes a category, after all others.
    ///
    /// # Errors
    ///
    /// Refuses without the permission, and a missing or long name.
    pub async fn create_category(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        request: CreateCategory,
    ) -> Result<Category> {
        self.space_with(user_id, space_id, Permissions::MANAGE_CHANNELS)?;
        if request.name.trim().is_empty() {
            return Err(ErrorCode::CategoryNameRequired.into());
        }
        let name = text::category_name(&request.name)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let space = app.space_with(user_id, space_id, Permissions::MANAGE_CHANNELS)?;
                let id = app.ids.next(CategoryId::new);
                write.execute(
                    "INSERT INTO channel_categories (id, space_id, name, position, created_at) VALUES (?1, ?2, ?3, \
                     (SELECT coalesce(max(position), -1) + 1 FROM channel_categories WHERE space_id = ?2), ?4)",
                    params![id, space_id, name, clock::now()],
                )?;
                app.facts.refresh_space(write, space_id)?;

                let category = load(write, &space, id)?.ok_or(ErrorCode::CategoryNotFound)?;
                let event = ServerEvent::CategoryCreated {
                    category: category.clone(),
                    space_id,
                };
                app.announce(write, Audience::Space(space_id), event);
                Ok::<_, Failure>(category)
            })
            .await
    }

    /// Changes the name or the place of a category.
    ///
    /// # Errors
    ///
    /// Refuses with `category_not_found`, without the permission, and values that are
    /// not all right.
    pub async fn edit_category(
        &self,
        user_id: UserId,
        id: CategoryId,
        request: EditCategory,
    ) -> Result<Category> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let space_id = space_of(write, id)?;
                let space = app.space_with(user_id, space_id, Permissions::MANAGE_CHANNELS)?;
                let mut category = load(write, &space, id)?.ok_or(ErrorCode::CategoryNotFound)?;
                if request.name.is_none() && request.position.is_none() {
                    return Err(ErrorCode::NoFieldsToUpdate.into());
                }

                if let Some(name) = &request.name {
                    category.name = text::category_name(name)?;
                }
                if let Some(position) = request.position {
                    category.position = text::position(position)?;
                }
                write.execute(
                    "UPDATE channel_categories SET name = ?2, position = ?3 WHERE id = ?1",
                    (id, &category.name, category.position),
                )?;

                app.announce_category(write, category.clone());
                Ok::<_, Failure>(category)
            })
            .await
    }

    /// Tells a space what a category looks like, once the facts say who sees it.
    pub(super) fn announce_category(&self, write: &mut Write<'_>, mut category: Category) {
        let app = self.clone();
        write.after_commit(move || {
            let space_id = category.space_id;
            category.is_private = app
                .facts
                .space(space_id)
                .is_some_and(|space| space.is_private_category(category.id));
            let event = ServerEvent::CategoryUpdated { category, space_id };
            app.hub.publish(&Audience::Space(space_id), &event);
        });
    }

    /// Deletes a category. Its channels stay, without what it said about permissions.
    ///
    /// # Errors
    ///
    /// Refuses with `category_not_found` or `missing_permission`.
    pub async fn delete_category(&self, user_id: UserId, id: CategoryId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let space_id = space_of(write, id)?;
                app.space_with(user_id, space_id, Permissions::MANAGE_CHANNELS)?;

                write.execute(
                    "UPDATE channels SET category_id = NULL WHERE category_id = ?1",
                    [id],
                )?;
                write.execute("DELETE FROM channel_categories WHERE id = ?1", [id])?;

                let event = ServerEvent::CategoryDeleted {
                    category_id: id,
                    space_id,
                };
                app.announce(write, Audience::Space(space_id), event);
                app.refresh_layout(write, space_id)
            })
            .await
    }
}

/// The space a category is in.
///
/// Read from the database, because nothing else asks for a category alone.
pub(super) fn space_of(connection: &Connection, id: CategoryId) -> Result<SpaceId> {
    connection
        .prepare_cached("SELECT space_id FROM channel_categories WHERE id = ?1")?
        .query_row([id], |row| row.get(0))
        .optional()?
        .ok_or_else(|| ErrorCode::CategoryNotFound.into())
}

/// The channels in a category.
pub(super) fn channels_of(connection: &Connection, id: CategoryId) -> Result<Vec<ConversationId>> {
    let ids = connection
        .prepare_cached("SELECT id FROM channels WHERE category_id = ?1 ORDER BY id")?
        .query_map([id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(ids)
}

/// A category as clients get it.
pub(super) fn load(
    connection: &Connection,
    space: &Space,
    id: CategoryId,
) -> Result<Option<Category>> {
    let category = connection
        .prepare_cached("SELECT name, position, created_at FROM channel_categories WHERE id = ?1")?
        .query_row([id], |row| {
            Ok(Category {
                id,
                space_id: space.id,
                name: row.get(0)?,
                position: row.get(1)?,
                is_private: space.is_private_category(id),
                created_at: row.get(2)?,
            })
        })
        .optional()?;
    Ok(category)
}
