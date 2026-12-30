//! The spaces and conversations of the sidebar, in the order somebody gave them.

use std::collections::BTreeSet;

use veyvox_domain::ids::{ConversationId, ItemId, SpaceId, UserId};
use veyvox_protocol::SpaceFolder;

use super::{Conversation, World, spaces::JoinedSpace};

/// One icon in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry<'a> {
    /// A space by itself.
    Space(&'a JoinedSpace),
    /// Spaces that somebody put together. There is at least one.
    Folder(&'a SpaceFolder, Vec<&'a JoinedSpace>),
}

/// An entry of the stored order.
enum Place {
    Space(SpaceId),
    Folder(ItemId),
}

impl World {
    /// The spaces and folders as somebody arranged them. What is not there any more is
    /// left out, and spaces that are in no place yet come last.
    #[must_use]
    pub fn rail(&self) -> Vec<Entry<'_>> {
        let mut entries = Vec::new();
        let mut placed = BTreeSet::new();
        let arranged = self.sidebar.layout.iter().flatten();
        for place in arranged.filter_map(place) {
            match place {
                Place::Space(id) => {
                    if let Some(space) = self.space(id)
                        && placed.insert(id)
                    {
                        entries.push(Entry::Space(space));
                    }
                }
                Place::Folder(id) => {
                    let folders = &self.sidebar.folders;
                    let Some(folder) = folders.iter().find(|folder| folder.id == id) else {
                        continue;
                    };
                    let spaces: Vec<_> = folder
                        .space_ids
                        .iter()
                        .filter(|id| placed.insert(**id))
                        .filter_map(|id| self.space(*id))
                        .collect();
                    if !spaces.is_empty() {
                        entries.push(Entry::Folder(folder, spaces));
                    }
                }
            }
        }
        let rest = self.spaces().filter(|it| !placed.contains(&it.space.id));
        entries.extend(rest.map(Entry::Space));
        entries
    }

    /// The conversations between the home button and the spaces: those somebody keeps
    /// there, and any other with something to read.
    #[must_use]
    pub fn rail_conversations(&self, open: Option<ConversationId>) -> Vec<&Conversation> {
        let kept = &self.sidebar.conversations;
        let waiting = self
            .conversations(open)
            .into_iter()
            .filter(|it| !kept.contains(&it.id) && self.unread.is_unread(it.id));
        kept.iter()
            .filter_map(|id| self.conversation(*id))
            .chain(waiting)
            .collect()
    }

    /// Whether there is something to read in a space.
    #[must_use]
    pub fn is_space_unread(&self, space: &JoinedSpace) -> bool {
        space.channels.keys().any(|id| self.unread.is_unread(*id))
    }

    /// How often one is mentioned in what is unread in a space.
    #[must_use]
    pub fn space_mentions(&self, space: &JoinedSpace) -> u32 {
        let unread = space
            .channels
            .keys()
            .filter(|id| self.unread.is_unread(**id));
        unread.map(|id| self.unread.mentions(*id)).sum()
    }

    /// Whether somebody is in a call of a space.
    #[must_use]
    pub fn is_space_in_call(&self, space: &JoinedSpace) -> bool {
        space
            .channels
            .keys()
            .any(|id| self.calls.room(*id).is_some())
    }

    /// Everybody in a call of a space, each once.
    #[must_use]
    pub fn people_in_calls(&self, space: &JoinedSpace) -> Vec<UserId> {
        let rooms = space.channels.keys().filter_map(|id| self.calls.room(*id));
        let mut people = Vec::new();
        for person in rooms.flat_map(|room| &room.people) {
            if !people.contains(person) {
                people.push(*person);
            }
        }
        people
    }
}

/// `{"t":"s","id":…}` for a space, `"f"` for a folder.
fn place(entry: &serde_json::Value) -> Option<Place> {
    let id = entry["id"].as_str()?;
    match entry["t"].as_str()? {
        "s" => id.parse().ok().map(Place::Space),
        "f" => id.parse().ok().map(Place::Folder),
        _ => None,
    }
}
