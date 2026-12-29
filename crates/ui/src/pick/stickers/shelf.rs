use std::collections::HashSet;

use dioxus::prelude::*;
use veyvox_client::api::Api;
use veyvox_domain::{
    ids::SpaceId,
    stickers::{AssetId, MAX_OWN_STICKERS, PackId},
};
use veyvox_protocol::stickers::{Library, PackItem, Sticker, StorePack};

use crate::{
    account::use_api,
    tasks::Keeper,
    texts::{Texts, use_texts},
};

/// Which stickers somebody looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Place {
    Own,
    /// The own ones as the library has them.
    Favorites,
    Private(PackId),
    Space(SpaceId),
    Store(PackId),
}

/// What is there instead of stickers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Form {
    Upload,
    Rename(Sticker),
}

/// A pack as it is shown to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Opened {
    pub(super) name: String,
    /// Whose it is, for that of a space.
    pub(super) space: Option<String>,
    pub(super) items: Vec<PackItem>,
}

impl Opened {
    /// A pack of the library. `None` if it is not there any more.
    pub(super) fn of(library: &Library, place: &Place) -> Option<Self> {
        let (pack, space) = match place {
            Place::Private(id) => {
                let pack = library.private_packs.iter().find(|pack| pack.id == *id)?;
                (pack, None)
            }
            Place::Space(id) => {
                let space = library.spaces.iter().find(|space| space.space_id == *id)?;
                (space.pack.as_ref()?, Some(space.name.clone()))
            }
            Place::Own | Place::Favorites | Place::Store(_) => return None,
        };
        Some(Self {
            name: pack.name.clone(),
            space,
            items: pack.items.clone(),
        })
    }

    pub(super) fn store(pack: StorePack) -> Self {
        Self {
            name: pack.name,
            space: None,
            items: pack.items.unwrap_or_default(),
        }
    }
}

/// Those whose name has the words in it.
pub(super) fn found<'a>(
    stickers: impl IntoIterator<Item = &'a Sticker>,
    words: &str,
) -> Vec<Sticker> {
    let words = words.trim().to_lowercase();
    stickers
        .into_iter()
        .filter(|sticker| sticker.name.to_lowercase().contains(&words))
        .cloned()
        .collect()
}

/// Puts new stickers, the last one first, before those that are there.
fn put_first(stickers: &mut Vec<Sticker>, added: Vec<Sticker>) {
    let ids: HashSet<AssetId> = added.iter().map(|sticker| sticker.id.clone()).collect();
    stickers.retain(|sticker| !ids.contains(&sticker.id));
    stickers.splice(0..0, added.into_iter().rev());
}

/// Everything the picker knows. It is asked for each time it opens: the server says nothing
/// by itself when stickers change.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Shelf {
    api: Signal<Option<Api>>,
    texts: Texts,
    keeper: Keeper,
    pub(super) own: Signal<Vec<Sticker>>,
    pub(super) is_loading: Signal<bool>,
    pub(super) library: Signal<Option<Library>>,
    pub(super) installed: Signal<Vec<StorePack>>,
    pub(super) place: Signal<Place>,
    pub(super) form: Signal<Option<Form>>,
    /// A form cannot be left while it waits for the server.
    pub(super) is_busy: Signal<bool>,
    pub(super) is_managing: Signal<bool>,
    pub(super) removing: Signal<Option<AssetId>>,
    pub(super) words: Signal<String>,
    pub(super) problem: Signal<String>,
    /// Stickers were just added.
    pub(super) is_saved: Signal<bool>,
}

pub(super) fn use_shelf() -> Shelf {
    let api = use_api();
    let texts = use_texts();
    let shelf = use_hook(|| Shelf {
        api,
        texts,
        keeper: Keeper::here(),
        own: Signal::new(Vec::new()),
        is_loading: Signal::new(true),
        library: Signal::new(None),
        installed: Signal::new(Vec::new()),
        place: Signal::new(Place::Own),
        form: Signal::new(None),
        is_busy: Signal::new(false),
        is_managing: Signal::new(false),
        removing: Signal::new(None),
        words: Signal::new(String::new()),
        problem: Signal::new(String::new()),
        is_saved: Signal::new(false),
    });
    use_hook(move || {
        shelf.load();
        shelf.load_library();
        shelf.load_installed();
    });
    shelf
}

impl Shelf {
    fn load(mut self) {
        let Some(api) = self.api.peek().clone() else {
            return;
        };
        self.keeper.spawn(async move {
            match api.stickers().await {
                Ok(stickers) => self.own.set(stickers),
                Err(failure) => self.problem.set(self.texts.failure(&failure)),
            }
            self.is_loading.set(false);
        });
    }

    fn load_library(mut self) {
        let Some(api) = self.api.peek().clone() else {
            return;
        };
        self.keeper.spawn(async move {
            // Without it there are only the own ones.
            if let Ok(library) = api.sticker_library().await {
                self.library.set(Some(library));
            }
        });
    }

    /// Asks again which packs of the store are at hand.
    pub(super) fn load_installed(mut self) {
        let Some(api) = self.api.peek().clone() else {
            return;
        };
        self.keeper.spawn(async move {
            // Without an answer those that were there stay.
            let Ok(packs) = api.installed_packs().await else {
                return;
            };
            let is_gone = matches!(
                &*self.place.peek(),
                Place::Store(id) if packs.iter().all(|pack| pack.id != *id)
            );
            self.installed.set(packs);
            if is_gone {
                self.place.set(Place::Own);
            }
        });
    }

    pub(super) fn is_full(self) -> bool {
        self.own.read().len() >= MAX_OWN_STICKERS
    }

    pub(super) fn open(mut self, form: Form) {
        self.problem.set(String::new());
        self.is_saved.set(false);
        self.form.set(Some(form));
    }

    pub(super) fn close_form(mut self) {
        self.form.set(None);
    }

    /// Whether there was a form that takes an Escape for itself.
    pub(super) fn leave_form(self) -> bool {
        let is_open = self.form.peek().is_some();
        if is_open && !*self.is_busy.peek() {
            self.close_form();
        }
        is_open
    }

    /// Stickers were uploaded. Without `is_done` some were refused and stay in the form.
    pub(super) fn add(mut self, added: Vec<Sticker>, is_done: bool) {
        put_first(&mut self.own.write(), added);
        self.load_library();
        if is_done {
            self.close_form();
            self.is_managing.set(false);
            self.is_saved.set(true);
        }
    }

    pub(super) fn renamed(mut self, sticker: &Sticker) {
        for known in self.own.write().iter_mut() {
            if known.id == sticker.id {
                known.name.clone_from(&sticker.name);
            }
        }
        if let Some(library) = &mut *self.library.write() {
            for known in &mut library.favorites {
                if known.sticker.id == sticker.id {
                    known.sticker.name.clone_from(&sticker.name);
                }
            }
        }
        self.close_form();
    }

    /// They have no tab when there are none.
    fn leave_empty_favorites(mut self) {
        let library = self.library.peek();
        let is_empty = library
            .as_ref()
            .is_none_or(|library| library.favorites.is_empty());
        drop(library);
        if is_empty && *self.place.peek() == Place::Favorites {
            self.place.set(Place::Own);
        }
    }

    pub(super) fn remove(mut self, id: AssetId) {
        let Some(api) = self.api.peek().clone() else {
            return;
        };
        self.removing.set(Some(id.clone()));
        self.problem.set(String::new());
        self.is_saved.set(false);
        self.keeper.spawn(async move {
            match api.drop_sticker(&id).await {
                Ok(()) => {
                    self.own.write().retain(|sticker| sticker.id != id);
                    if let Some(library) = &mut *self.library.write() {
                        library
                            .favorites
                            .retain(|favorite| favorite.sticker.id != id);
                    }
                    self.leave_empty_favorites();
                }
                Err(failure) => self.problem.set(self.texts.failure(&failure)),
            }
            self.removing.set(None);
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sticker(letter: char, name: &str) -> Sticker {
        Sticker {
            id: letter.to_string().repeat(64).parse().unwrap(),
            name: name.to_owned(),
            token: String::new(),
        }
    }

    fn names(stickers: &[Sticker]) -> Vec<&str> {
        stickers
            .iter()
            .map(|sticker| sticker.name.as_str())
            .collect()
    }

    fn library() -> Library {
        let pack = |id: &str, scope: &str| {
            json!({
                "id": id, "name": format!("Pack {id}"), "description": null, "scopeType": scope,
                "spaceId": null, "creatorId": null, "creatorName": null, "currentVersion": 1,
                "status": "active", "canManage": true, "canAdd": true, "itemCount": 0,
                "itemLimit": 30, "items": [],
            })
        };
        let space = |id: &str, pack| {
            json!({
                "spaceId": id, "name": format!("Space {id}"), "icon": null, "avatarColor": null,
                "canCreate": true, "canManage": true, "pack": pack,
            })
        };
        serde_json::from_value(json!({
            "privatePacks": [pack("a", "user")],
            "spaces": [space("1", pack("b", "space")), space("2", serde_json::Value::Null)],
            "favorites": [],
        }))
        .unwrap()
    }

    #[test]
    fn stickers_are_found_by_a_part_of_their_name_however_it_is_written() {
        let all = [sticker('a', "Happy CAT"), sticker('b', "Dog")];

        assert_eq!(names(&found(&all, " cat ")), ["Happy CAT"]);
        assert_eq!(names(&found(&all, "  ")), ["Happy CAT", "Dog"]);
        assert_eq!(names(&found(&all, "bird")), [""; 0]);
    }

    #[test]
    fn the_newest_stickers_are_first_and_nothing_is_there_twice() {
        let mut stickers = vec![sticker('a', "Old"), sticker('b', "Same")];
        put_first(
            &mut stickers,
            vec![sticker('b', "Same"), sticker('c', "Newest")],
        );

        assert_eq!(names(&stickers), ["Newest", "Same", "Old"]);
    }

    #[test]
    fn a_pack_says_whose_it_is_only_if_it_is_of_a_space() {
        let library = library();
        let private = Opened::of(&library, &Place::Private("a".parse().unwrap())).unwrap();
        let space = Opened::of(&library, &Place::Space(SpaceId::new(1))).unwrap();

        assert_eq!((private.name.as_str(), private.space), ("Pack a", None));
        assert_eq!(space.name, "Pack b");
        assert_eq!(space.space.as_deref(), Some("Space 1"));
    }

    #[test]
    fn what_is_not_in_the_library_cannot_be_opened() {
        let library = library();
        let gone = "z".parse().unwrap();
        for place in [
            Place::Own,
            Place::Private(gone),
            Place::Space(SpaceId::new(2)),
            Place::Space(SpaceId::new(3)),
        ] {
            assert_eq!(Opened::of(&library, &place), None, "{place:?}");
        }
    }
}
