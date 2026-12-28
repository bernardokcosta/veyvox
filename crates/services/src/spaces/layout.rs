//! How somebody arranges their spaces: in which order and in which folders.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::json;
use veyvox_domain::ids::{ItemId, SpaceId, UserId};
use veyvox_protocol::{ErrorCode, ServerEvent, SpaceFolder, SpaceLayout};
use veyvox_store::{Write, rusqlite::params};

use crate::{
    App, Failure, Refusal, Result, clock,
    hub::Audience,
    ready::{load_folders, load_layout},
};

/// What a client calls a folder that has no id yet starts with this.
const NEW_FOLDER: &str = "new:";
/// The longest name of a folder, in UTF-16 units.
const NAME_MAX: usize = 100;
/// The longest color, in UTF-16 units.
const COLOR_MAX: usize = 32;

/// `PUT /users/@me/space-layout`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeLayout {
    pub items: Vec<LayoutItem>,
    pub folders: BTreeMap<String, FolderContent>,
    pub updated_at: Option<i64>,
}

/// A place in the sidebar.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "t", content = "id")]
pub enum LayoutItem {
    /// A space.
    #[serde(rename = "s")]
    Space(SpaceId),
    /// A folder, by its id or by what the client calls a new one.
    #[serde(rename = "f")]
    Folder(String),
}

/// A folder and the spaces in it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct FolderContent {
    pub name: Option<String>,
    pub color: Option<String>,
    pub space_ids: Vec<SpaceId>,
}

/// The arrangement as it is now.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Layout {
    pub items: SpaceLayout,
    pub folders: Vec<SpaceFolder>,
    pub updated_at: i64,
}

impl App {
    /// Arranges somebody's spaces. An arrangement older than the one there is loses,
    /// and the answer is the one there is.
    ///
    /// # Errors
    ///
    /// Refuses with `validation_failed` spaces they are not in and folders of others.
    pub async fn arrange_spaces(&self, user_id: UserId, change: ChangeLayout) -> Result<Layout> {
        if change.updated_at.is_some_and(|updated_at| updated_at < 0) {
            return Err(invalid("updatedAt"));
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                if let Some((items, updated_at)) = load_layout(write, user_id)?
                    && change.updated_at.is_some_and(|sent| sent < updated_at)
                {
                    return Ok(Layout { items, folders: load_folders(write, user_id)?, updated_at });
                }

                let folders = app.store_folders(write, user_id, &change)?;
                let items = change
                    .items
                    .iter()
                    .map(|item| match item {
                        LayoutItem::Space(id) => Ok(json!({ "t": "s", "id": id })),
                        LayoutItem::Folder(key) => {
                            let id = folders.get(key).ok_or_else(|| invalid("items"))?;
                            Ok(json!({ "t": "f", "id": id }))
                        }
                    })
                    .collect::<Result<SpaceLayout>>()?;
                let updated_at = change.updated_at.unwrap_or_else(clock::now);
                write.execute(
                    "INSERT INTO user_space_layout (user_id, layout, updated_at) VALUES (?1, ?2, ?3) \
                     ON CONFLICT DO UPDATE SET layout = excluded.layout, updated_at = excluded.updated_at",
                    params![user_id, json!(items).to_string(), updated_at],
                )?;

                let folders = load_folders(write, user_id)?;
                let event = ServerEvent::SpaceLayoutUpdated {
                    layout: items.clone(),
                    folders: folders.clone(),
                    updated_at: Some(updated_at),
                };
                app.announce(write, Audience::User(user_id), event);
                Ok::<_, Failure>(Layout { items, folders, updated_at })
            })
            .await
    }

    /// Stores the folders and returns the id of each, by what the client calls it.
    fn store_folders<'a>(
        &self,
        write: &Write<'_>,
        user_id: UserId,
        change: &'a ChangeLayout,
    ) -> Result<BTreeMap<&'a String, ItemId>> {
        let own_spaces: HashSet<_> = self
            .facts
            .spaces_of(user_id)
            .iter()
            .map(|space| space.id)
            .collect();
        let is_own =
            |item: &LayoutItem| !matches!(item, LayoutItem::Space(id) if !own_spaces.contains(id));
        if !change.items.iter().all(is_own) {
            return Err(invalid("items"));
        }
        let mut old: HashSet<ItemId> = load_folders(write, user_id)?
            .into_iter()
            .map(|folder| folder.id)
            .collect();

        let mut ids = BTreeMap::new();
        for (key, folder) in &change.folders {
            let is_short = |text: &Option<String>, most| {
                text.as_deref()
                    .is_none_or(|text| text.encode_utf16().count() <= most)
            };
            let mut seen = HashSet::new();
            let has_own_spaces = folder
                .space_ids
                .iter()
                .all(|id| own_spaces.contains(id) && seen.insert(id));
            if !has_own_spaces
                || !is_short(&folder.name, NAME_MAX)
                || !is_short(&folder.color, COLOR_MAX)
            {
                return Err(invalid("folders"));
            }

            let id = if key
                .strip_prefix(NEW_FOLDER)
                .is_some_and(|name| !name.is_empty())
            {
                self.ids.next(ItemId::new)
            } else {
                key.parse()
                    .ok()
                    .filter(|id| old.remove(id))
                    .ok_or_else(|| invalid("folders"))?
            };
            write.execute(
                "INSERT INTO space_folders (id, user_id, name, color, created_at) VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT DO UPDATE SET name = excluded.name, color = excluded.color",
                params![id, user_id, folder.name, folder.color, clock::now()],
            )?;
            write.execute(
                "DELETE FROM space_folder_members WHERE folder_id = ?1",
                [id],
            )?;
            for (space_id, position) in folder.space_ids.iter().zip(0_i64..) {
                write.execute(
                    "INSERT INTO space_folder_members (folder_id, space_id, position) VALUES (?1, ?2, ?3)",
                    (id, space_id, position),
                )?;
            }
            ids.insert(key, id);
        }

        for id in old {
            write.execute("DELETE FROM space_folders WHERE id = ?1", [id])?;
        }
        Ok(ids)
    }
}

fn invalid(field: &str) -> Failure {
    Refusal::new(ErrorCode::ValidationFailed)
        .with("field", field)
        .into()
}
