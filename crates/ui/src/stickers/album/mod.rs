//! Private packs and those of spaces, as they are changed in the settings.

mod line;
mod tiles;

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::api::{Answer, Api};
use veyvox_domain::stickers::{PackId, PackItemId};
use veyvox_protocol::stickers::{AlbumView, Library};

pub(crate) use self::line::LineForm;
use self::tiles::Tiles;
use super::{Chosen, choose_one, name_of, use_max_size};
use crate::{
    account::use_api,
    host::{Host, use_host},
    layers::{Layers, use_layers},
    tasks::Keeper,
    texts::{Texts, use_texts},
};

/// A picture that waits for a name, and the pack it goes into.
#[derive(Debug, Clone, PartialEq)]
struct Adding {
    pack: PackId,
    picture: Chosen,
}

/// A page of the settings with packs on it. They are read again after each change: others
/// can change that of a space too.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct AlbumDesk {
    /// A part that began something may be gone before it is done.
    keeper: Keeper,
    layers: Layers,
    host: CopyValue<Rc<dyn Host>>,
    api: Signal<Option<Api>>,
    texts: Texts,
    max_mb: ReadSignal<u64>,
    /// `None` until the server answers.
    pub(crate) library: Signal<Option<Library>>,
    pub(crate) is_busy: Signal<bool>,
    problem: Signal<String>,
    /// The key of what went well.
    done: Signal<Option<&'static str>>,
    adding: Signal<Option<Adding>>,
    renaming: Signal<Option<PackItemId>>,
}

pub(crate) fn use_album_desk() -> AlbumDesk {
    let api = use_api();
    let host = use_host();
    let layers = use_layers();
    let texts = use_texts();
    let max_mb = use_max_size();
    let desk = use_hook(|| AlbumDesk {
        keeper: Keeper::here(),
        layers,
        host: CopyValue::new(host),
        api,
        texts,
        max_mb,
        library: Signal::new(None),
        is_busy: Signal::new(false),
        problem: Signal::new(String::new()),
        done: Signal::new(None),
        adding: Signal::new(None),
        renaming: Signal::new(None),
    });
    use_future(move || desk.load());
    use_drop(move || desk.drop_picture());
    desk
}

impl AlbumDesk {
    async fn load(mut self) {
        let Some(api) = self.api.peek().clone() else {
            return;
        };
        match api.sticker_library().await {
            Ok(library) => self.library.set(Some(library)),
            Err(failure) => self.problem.set(self.texts.failure(&failure)),
        }
    }

    /// Asks the server to change something. `then` hears its answer before the packs are
    /// read again.
    pub(crate) fn change<T: 'static>(
        mut self,
        ask: impl AsyncFnOnce(Api) -> Answer<T> + 'static,
        then: impl FnOnce(T) + 'static,
    ) {
        let Some(api) = self.api.peek().clone() else {
            return;
        };
        if *self.is_busy.peek() {
            return;
        }
        self.is_busy.set(true);
        self.problem.set(String::new());
        self.done.set(None);
        self.keeper.spawn(async move {
            match ask(api).await {
                Ok(answer) => {
                    then(answer);
                    self.load().await;
                    self.layers.give_focus_back();
                }
                Err(failure) => self.problem.set(self.texts.failure(&failure)),
            }
            self.is_busy.set(false);
        });
    }

    /// Says what went well.
    pub(crate) fn say(mut self, key: &'static str) {
        self.done.set(Some(key));
    }

    /// Lets somebody choose a picture for a pack.
    pub(crate) fn choose(mut self, pack: PackId) {
        let host = self.host.peek().clone();
        self.keeper.spawn(async move {
            let max_mb = *self.max_mb.peek();
            let Some(chosen) = choose_one(host, max_mb).await else {
                return;
            };
            self.done.set(None);
            match chosen {
                Ok(picture) => {
                    self.problem.set(String::new());
                    self.adding.set(Some(Adding { pack, picture }));
                }
                Err(unfit) => self.problem.set(unfit.text(self.texts, max_mb)),
            }
        });
    }

    fn drop_picture(mut self) {
        if let Some(adding) = self.adding.take() {
            self.host.peek().forget_file(&adding.picture.file);
        }
    }

    fn add(mut self, name: String) {
        let Some(Adding { pack, picture }) = self.adding.peek().clone() else {
            return;
        };
        let host = self.host.peek().clone();
        self.keeper.spawn(async move {
            let Some(bytes) = host.read(&picture.file).await else {
                self.problem
                    .set(self.texts.get("uploads:failure.fileUnavailable"));
                return;
            };
            self.change(
                async move |api| api.add_album_item(&pack, &name, &bytes).await,
                move |_| {
                    self.drop_picture();
                    self.say("chat:stickers.saved");
                },
            );
        });
    }

    fn rename(mut self, pack: PackId, item: PackItemId, name: String) {
        self.change(
            async move |api| api.rename_album_item(&pack, &item, &name).await,
            move |_| self.renaming.set(None),
        );
    }

    fn remove(self, pack: PackId, item: PackItemId) {
        self.change(
            async move |api| api.remove_album_item(&pack, &item).await,
            |()| {},
        );
    }
}

/// What the page is about, and how the last change went.
#[component]
pub(crate) fn AlbumTitle(desk: AlbumDesk, title: String, description: String) -> Element {
    rsx! {
        div {
            h2 { class: "text-lg font-semibold text-txt-primary", {title} }
            p { class: "mt-1 text-sm text-txt-secondary", {description} }
        }
        AlbumNews { desk }
    }
}

/// How the last change went.
#[component]
pub(crate) fn AlbumNews(desk: AlbumDesk) -> Element {
    let texts = use_texts();
    let is_adding = desk.adding.read().is_some();
    rsx! {
        // While a picture waits, it is said next to it.
        if !desk.problem.read().is_empty() && !is_adding {
            p {
                role: "alert",
                class: "album-news rounded-lg bg-accent-rose/10 px-3 py-2 text-sm text-txt-danger",
                "{desk.problem}"
            }
        }
        if let Some(done) = (desk.done)() {
            p {
                role: "status",
                class: "album-news rounded-lg bg-accent-mint/10 px-3 py-2 text-sm text-txt-positive",
                {texts.get(done)}
            }
        }
    }
}

/// The stickers of a pack, and the forms for a new one and for another name.
#[component]
pub(crate) fn AlbumItems(desk: AlbumDesk, album: ReadSignal<AlbumView>) -> Element {
    const FORM: &str = "mt-4 flex flex-wrap items-center gap-2 rounded-lg border border-border-soft bg-surface-base/50 p-2";

    let texts = use_texts();
    let mut renaming = desk.renaming;
    let shown = album.read();
    let adding = desk
        .adding
        .read()
        .clone()
        .filter(|adding| adding.pack == shown.id);
    let renamed = renaming.read().clone();
    let renamed = renamed.and_then(|id| shown.items.iter().find(|item| item.id == id));
    let is_busy = (desk.is_busy)();
    rsx! {
        for Adding { picture , .. } in adding {
            LineForm {
                key: "{picture.preview}",
                class: FORM,
                picture: picture.preview,
                first_name: name_of(&picture.file.name),
                label: texts.get("settings:stickers.itemName"),
                does: texts.get("chat:stickers.addMore"),
                is_busy,
                onsubmit: move |name| desk.add(name),
                onclose: move |()| desk.drop_picture(),
            }
            if !desk.problem.read().is_empty() {
                p {
                    role: "alert",
                    class: "mt-2 rounded-lg bg-accent-rose/10 px-3 py-2 text-sm text-txt-danger",
                    "{desk.problem}"
                }
            }
        }
        for item in renamed {
            LineForm {
                key: "{item.id}",
                class: FORM,
                first_name: item.name.clone(),
                label: texts.get("settings:stickers.itemName"),
                does: texts.get("chat:stickers.rename"),
                is_busy,
                onsubmit: {
                    let id = item.id.clone();
                    move |name| desk.rename(album.peek().id.clone(), id.clone(), name)
                },
                onclose: move |()| renaming.set(None),
            }
        }
        Tiles {
            items: shown.items.clone(),
            can_change: shown.can_manage,
            onrename: move |id| renaming.set(Some(id)),
            onremove: move |id| desk.remove(album.peek().id.clone(), id),
        }
    }
}

/// Lets somebody choose a picture for a pack, if there is room for one.
#[component]
pub(crate) fn AddButton(desk: AlbumDesk, album: ReadSignal<AlbumView>, name: String) -> Element {
    let is_full = {
        let album = album.read();
        i64::try_from(album.item_count).is_ok_and(|has| has >= album.item_limit)
    };
    let is_off = (desk.is_busy)() || is_full;
    rsx! {
        button {
            r#type: "button",
            disabled: is_off,
            class: "sticker-primary-button",
            onclick: move |_| {
                if !is_off {
                    desk.choose(album.peek().id.clone());
                }
            },
            {name}
        }
    }
}
