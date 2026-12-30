//! Moving the spaces and folders of the sidebar around.

use std::collections::BTreeMap;

use veyvox_domain::ids::{ItemId, SpaceId};
use veyvox_protocol::{
    SpaceFolder,
    spaces::{ChangeLayout, FolderContent, Layout, LayoutItem, NEW_FOLDER},
};

use super::{World, rail::Entry};

/// Folders below this are only known here: the server gives far larger ids.
const FIRST_GIVEN: u64 = 1 << 16;

/// Everything in the sidebar, in its order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrangement(Vec<Entrant>);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Entrant {
    Space(SpaceId),
    Folder(Folder),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Folder {
    id: ItemId,
    name: Option<String>,
    color: Option<String>,
    spaces: Vec<SpaceId>,
}

/// What can be moved, and what something is moved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    /// A space, in a folder or not.
    Space(SpaceId),
    /// A folder.
    Folder(ItemId),
}

/// Where something goes, seen from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Before it.
    Before,
    /// After it.
    After,
    /// Into it: into a folder, or into a new one with that space.
    Into,
}

impl Entrant {
    const fn piece(&self) -> Piece {
        match self {
            Self::Space(id) => Piece::Space(*id),
            Self::Folder(folder) => Piece::Folder(folder.id),
        }
    }
}

impl Arrangement {
    /// Spaces by themselves, and folders with theirs.
    #[must_use]
    pub fn new(entries: impl IntoIterator<Item = (Option<ItemId>, Vec<SpaceId>)>) -> Self {
        let entries = entries
            .into_iter()
            .flat_map(|(folder, spaces)| match folder {
                None => spaces.into_iter().map(Entrant::Space).collect(),
                Some(id) => vec![Entrant::Folder(Folder {
                    id,
                    name: None,
                    color: None,
                    spaces,
                })],
            });
        Self(entries.collect())
    }

    /// As it is shown now.
    #[must_use]
    pub fn of(world: &World) -> Self {
        let entries = world.rail().into_iter();
        Self(
            entries
                .map(|entry| match entry {
                    Entry::Space(space) => Entrant::Space(space.id()),
                    Entry::Folder(folder, spaces) => Entrant::Folder(Folder {
                        id: folder.id,
                        name: folder.name.clone(),
                        color: folder.color.clone(),
                        spaces: spaces
                            .into_iter()
                            .map(super::spaces::JoinedSpace::id)
                            .collect(),
                    }),
                })
                .collect(),
        )
    }

    /// Everything that is not in a folder, in its order.
    pub fn pieces(&self) -> impl Iterator<Item = Piece> {
        self.0.iter().map(Entrant::piece)
    }

    /// What is in a folder, in its order.
    #[must_use]
    pub fn inside(&self, folder: ItemId) -> &[SpaceId] {
        let mut folders = self.0.iter().filter_map(|entry| match entry {
            Entrant::Folder(it) => Some(it),
            Entrant::Space(_) => None,
        });
        let found = folders.find(|it| it.id == folder);
        found.map_or(&[], |folder| &folder.spaces)
    }

    /// After a space or folder was put beside or into another. `None` if that changes
    /// nothing, or cannot be.
    #[must_use]
    pub fn moved(&self, what: Piece, side: Side, target: Piece) -> Option<Self> {
        if what == target {
            return None;
        }
        let mut entries = self.0.clone();
        let taken = match what {
            Piece::Space(id) => {
                take_space(&mut entries, id)?;
                Entrant::Space(id)
            }
            Piece::Folder(_) => {
                let place = entries.iter().position(|entry| entry.piece() == what)?;
                entries.remove(place)
            }
        };
        let place = entries.iter().position(|entry| entry.piece() == target)?;
        match (side, taken) {
            (Side::Before, taken) => entries.insert(place, taken),
            (Side::After, taken) => entries.insert(place + 1, taken),
            (Side::Into, Entrant::Space(space)) => {
                let new = self.unused_id();
                match &mut entries[place] {
                    Entrant::Folder(folder) => folder.spaces.push(space),
                    Entrant::Space(first) => {
                        let spaces = vec![*first, space];
                        entries[place] = Entrant::Folder(Folder {
                            id: new,
                            name: None,
                            color: None,
                            spaces,
                        });
                    }
                }
            }
            (Side::Into, Entrant::Folder(_)) => return None,
        }

        let entries = entries.into_iter().filter_map(|entry| match entry {
            // What is left when the last but one goes is no folder any more.
            Entrant::Folder(folder)
                if folder.spaces.len() < 2.min(self.inside(folder.id).len()) =>
            {
                folder.spaces.first().map(|space| Entrant::Space(*space))
            }
            entry => Some(entry),
        });
        Some(Self(entries.collect())).filter(|new| new != self)
    }

    /// After a space was put beside another of the same folder.
    #[must_use]
    pub fn moved_within(
        &self,
        folder: ItemId,
        space: SpaceId,
        side: Side,
        target: SpaceId,
    ) -> Option<Self> {
        self.with_folder(folder, |folder| {
            let from = folder.spaces.iter().position(|id| *id == space);
            if let Some(from) = from.filter(|_| space != target) {
                folder.spaces.remove(from);
                let place = folder.spaces.iter().position(|id| *id == target);
                let place = place.map_or(from, |place| place + usize::from(side == Side::After));
                folder.spaces.insert(place, space);
            }
        })
    }

    /// With a space in a folder of its own, to which others can be added.
    #[must_use]
    pub fn put_in_folder(&self, space: SpaceId) -> Option<Self> {
        let place = self.0.iter().position(|it| *it == Entrant::Space(space))?;
        let mut new = self.clone();
        new.0[place] = Entrant::Folder(Folder {
            id: self.unused_id(),
            name: None,
            color: None,
            spaces: vec![space],
        });
        Some(new)
    }

    /// The folder that a space is in.
    #[must_use]
    pub fn folder_of(&self, space: SpaceId) -> Option<ItemId> {
        self.0.iter().find_map(|entry| match entry {
            Entrant::Folder(folder) if folder.spaces.contains(&space) => Some(folder.id),
            _ => None,
        })
    }

    /// Every folder and what it is called.
    pub fn folders(&self) -> impl Iterator<Item = (ItemId, Option<&str>)> {
        self.0.iter().filter_map(|entry| match entry {
            Entrant::Folder(folder) => Some((folder.id, folder.name.as_deref())),
            Entrant::Space(_) => None,
        })
    }

    /// With another name for a folder. An empty one is none.
    #[must_use]
    pub fn renamed(&self, folder: ItemId, name: &str) -> Option<Self> {
        let name = Some(name.trim().to_owned()).filter(|name| !name.is_empty());
        self.with_folder(folder, |folder| folder.name = name)
    }

    /// With another colour for a folder, or the one that all have.
    #[must_use]
    pub fn colored(&self, folder: ItemId, color: Option<String>) -> Option<Self> {
        self.with_folder(folder, |folder| folder.color = color)
    }

    /// With the spaces of a folder where that was.
    #[must_use]
    pub fn ungrouped(&self, folder: ItemId) -> Option<Self> {
        let entries = self.0.iter().flat_map(|entry| match entry {
            Entrant::Folder(it) if it.id == folder => {
                it.spaces.iter().copied().map(Entrant::Space).collect()
            }
            entry => vec![entry.clone()],
        });
        Some(Self(entries.collect())).filter(|new| new != self)
    }

    fn with_folder(&self, id: ItemId, change: impl FnOnce(&mut Folder)) -> Option<Self> {
        let mut new = self.clone();
        let folder = new.0.iter_mut().find_map(|entry| match entry {
            Entrant::Folder(folder) if folder.id == id => Some(folder),
            _ => None,
        })?;
        change(folder);
        Some(new).filter(|new| new != self)
    }

    fn unused_id(&self) -> ItemId {
        let is_used = |id: &ItemId| self.pieces().any(|piece| piece == Piece::Folder(*id));
        let mut own = (1..FIRST_GIVEN).map(ItemId::new);
        own.find(|id| !is_used(id)).unwrap_or(ItemId::new(1))
    }

    /// What the server is told.
    #[must_use]
    pub fn request(&self, updated_at: i64) -> ChangeLayout {
        let key = |id: ItemId| {
            if id.get() < FIRST_GIVEN {
                format!("{NEW_FOLDER}{id}")
            } else {
                id.to_string()
            }
        };
        let mut folders = BTreeMap::new();
        let mut items = Vec::with_capacity(self.0.len());
        for entry in &self.0 {
            items.push(match entry {
                Entrant::Space(id) => LayoutItem::Space(*id),
                Entrant::Folder(folder) => {
                    let content = FolderContent {
                        name: folder.name.clone(),
                        color: folder.color.clone(),
                        space_ids: folder.spaces.clone(),
                    };
                    folders.insert(key(folder.id), content);
                    LayoutItem::Folder(key(folder.id))
                }
            });
        }
        ChangeLayout {
            items,
            folders,
            updated_at: Some(updated_at),
        }
    }
}

fn take_space(entries: &mut Vec<Entrant>, id: SpaceId) -> Option<()> {
    if let Some(place) = entries.iter().position(|it| *it == Entrant::Space(id)) {
        entries.remove(place);
        return Some(());
    }
    entries.iter_mut().find_map(|entry| match entry {
        Entrant::Folder(folder) => {
            let place = folder.spaces.iter().position(|space| *space == id)?;
            folder.spaces.remove(place);
            Some(())
        }
        Entrant::Space(_) => None,
    })
}

impl World {
    /// Shows the spaces in another order, before the server knows. Returns what to tell it.
    pub fn arrange_spaces(&mut self, new: &Arrangement) -> ChangeLayout {
        // The server takes the later one of two, and clocks differ.
        let updated_at = self.now_ms.max(self.sidebar.updated_at + 1);
        let request = new.request(updated_at);
        let layout = request.items.iter().map(|item| match item {
            LayoutItem::Space(id) => serde_json::json!({ "t": "s", "id": id }),
            LayoutItem::Folder(key) => {
                let id = key.strip_prefix(NEW_FOLDER).unwrap_or(key);
                serde_json::json!({ "t": "f", "id": id })
            }
        });
        self.sidebar.layout = Some(layout.collect());
        self.sidebar.folders = new
            .0
            .iter()
            .filter_map(|entry| match entry {
                Entrant::Folder(folder) => Some(folder),
                Entrant::Space(_) => None,
            })
            .zip(0..)
            .map(|(folder, position)| SpaceFolder {
                id: folder.id,
                user_id: self.me.id,
                name: folder.name.clone(),
                color: folder.color.clone(),
                position,
                space_ids: folder.spaces.clone(),
            })
            .collect();
        self.sidebar.updated_at = updated_at;
        request
    }

    /// The server knows. A later change stays.
    pub fn spaces_arranged(&mut self, layout: Layout) {
        if layout.updated_at >= self.sidebar.updated_at {
            self.sidebar.layout = Some(layout.items);
            self.sidebar.folders = layout.folders;
            self.sidebar.updated_at = layout.updated_at;
        }
    }

    /// The server did not take the order of this time: it goes back to `before`, unless it
    /// changed again meanwhile.
    pub fn spaces_not_arranged(&mut self, before: &Arrangement, updated_at: i64) {
        if self.sidebar.updated_at == updated_at {
            self.arrange_spaces(before);
            self.sidebar.updated_at = updated_at;
        }
    }
}
