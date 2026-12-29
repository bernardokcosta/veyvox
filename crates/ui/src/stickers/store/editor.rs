//! Makes a pack for the store, or changes one.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::{
    api::{Api, Failure},
    files::Outbound,
};
use veyvox_domain::stickers::{
    PACK_DESCRIPTION_MAX, PackId, PackItemId, PackStatus, STICKER_NAME_MAX, Scope,
};
use veyvox_protocol::stickers::{NewPack, PackChange, PackDraft, PackItem};

use super::{
    desk::stage,
    frame::{Frame, Leave},
};
use crate::{
    account::use_api,
    host::{Host, use_host},
    layers::{Layers, use_held, use_layers},
    parts::Drawn,
    stickers::{CROSS, NameField, bad_name, name_of, prepare, small, use_max_size},
    tasks::Keeper,
    texts::{Texts, use_texts},
};

const UP: &str = "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M17 8l-5-5-5 5M12 3v12";

/// What the server is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Loading,
    /// Pictures are on their way, or one is removed.
    Changing,
    Submitting,
}

/// A pack that is worked on. Its stickers are at the server at once, its name and what it
/// is about only when it is sent to the admins.
#[derive(Clone, Copy, PartialEq)]
struct Bench {
    /// A part that began something may be gone before it is done.
    keeper: Keeper,
    layers: Layers,
    host: CopyValue<Rc<dyn Host>>,
    api: Signal<Option<Api>>,
    texts: Texts,
    max_mb: ReadSignal<u64>,
    /// `None` until there is something to keep.
    id: Signal<Option<PackId>>,
    name: Signal<String>,
    description: Signal<String>,
    items: Signal<Vec<PackItem>>,
    stage: Signal<PackStatus>,
    work: Signal<Option<Work>>,
    problem: Signal<String>,
}

/// How many stickers more a pack of the store can have.
fn room(has: usize) -> usize {
    let most = usize::try_from(Scope::Store.max_items()).unwrap_or_default();
    most.saturating_sub(has)
}

impl Bench {
    fn is_locked(self) -> bool {
        let is_open = matches!(*self.stage.read(), PackStatus::Draft | PackStatus::Rejected);
        !is_open || self.work.read().is_some()
    }

    fn fail(mut self, failure: &Failure) {
        self.problem.set(self.texts.failure(failure));
    }

    fn load(mut self, id: PackId) {
        let Some(api) = self.api.peek().clone() else {
            return;
        };
        self.work.set(Some(Work::Loading));
        self.keeper.spawn(async move {
            match api.pack_to_edit(&id).await {
                Ok(pack) => {
                    self.stage.set(stage(&pack));
                    self.id.set(Some(id));
                    self.name.set(pack.name);
                    self.description.set(pack.description.unwrap_or_default());
                    self.items.set(pack.items.unwrap_or_default());
                }
                Err(failure) => {
                    // Nothing can be done with what is not known.
                    self.stage.set(PackStatus::Deleted);
                    self.fail(&failure);
                }
            }
            self.work.set(None);
        });
    }

    fn choose(self) {
        if self.is_locked() {
            return;
        }
        let files = self.host.peek().choose_files();
        self.keeper
            .spawn(async move { self.add(files.await).await });
    }

    /// Sends pictures. The first ones make a pack of what was only a form.
    async fn add(mut self, files: Vec<Outbound>) {
        if self.is_locked() || files.is_empty() {
            return;
        }
        let Some(api) = self.api.peek().clone() else {
            return;
        };
        self.problem.set(String::new());
        if self.id.peek().is_none()
            && let Some(why) = bad_name(&self.name.peek(), self.texts)
        {
            self.problem.set(why);
            return;
        }
        self.work.set(Some(Work::Changing));
        if let Err(failure) = self.send(&api, files).await {
            self.fail(&failure);
        }
        self.work.set(None);
        // Where the first pictures are dropped is gone now.
        self.layers.give_focus_back();
    }

    async fn send(mut self, api: &Api, files: Vec<Outbound>) -> Result<(), Failure> {
        let id = self.pack(api).await?;
        let room = room(self.items.peek().len());
        if room == 0 {
            self.problem.set(self.texts.get("chat:stickers.full"));
        }
        let host = self.host.peek().clone();
        let max_mb = *self.max_mb.peek();
        for file in files.into_iter().take(room) {
            let file = match prepare(&host, file, max_mb).await {
                Ok(chosen) => chosen.file,
                Err(unfit) => {
                    self.problem.set(unfit.text(self.texts, max_mb));
                    continue;
                }
            };
            let Some(picture) = host.read(&file).await else {
                self.problem
                    .set(self.texts.get("uploads:failure.fileUnavailable"));
                continue;
            };
            let item = api
                .add_pack_item(&id, &name_of(&file.name), &picture)
                .await?;
            self.items.write().push(item);
        }
        Ok(())
    }

    /// The pack at the server, which is made if there is none.
    async fn pack(mut self, api: &Api) -> Result<PackId, Failure> {
        if let Some(id) = self.id.peek().clone() {
            return Ok(id);
        }
        let description = self.description.peek().trim().to_owned();
        let new = NewPack {
            name: self.name.peek().trim().to_owned(),
            description: Some(description).filter(|text| !text.is_empty()),
            cover_asset_id: None,
        };
        let (PackDraft::New { id, .. } | PackDraft::Next { id, .. }) =
            api.create_pack(&new).await?;
        self.id.set(Some(id.clone()));
        Ok(id)
    }

    fn remove(mut self, item: PackItemId) {
        let (Some(api), Some(id)) = (self.api.peek().clone(), self.id.peek().clone()) else {
            return;
        };
        if self.is_locked() {
            return;
        }
        self.work.set(Some(Work::Changing));
        self.keeper.spawn(async move {
            match api.remove_pack_item(&id, &item).await {
                Ok(()) => {
                    self.items.write().retain(|it| it.id != item);
                    self.layers.give_focus_back();
                }
                Err(failure) => self.fail(&failure),
            }
            self.work.set(None);
        });
    }

    /// Sends it to the admins.
    fn submit(mut self, ondone: Callback<()>) {
        let (Some(api), Some(id)) = (self.api.peek().clone(), self.id.peek().clone()) else {
            return;
        };
        if self.is_locked() || self.items.peek().is_empty() {
            return;
        }
        if let Some(why) = bad_name(&self.name.peek(), self.texts) {
            self.problem.set(why);
            return;
        }
        let change = PackChange {
            name: self.name.peek().trim().to_owned(),
            description: Some(self.description.peek().trim().to_owned()),
        };
        self.work.set(Some(Work::Submitting));
        self.problem.set(String::new());
        self.keeper.spawn(async move {
            let answer = match api.change_pack(&id, &change).await {
                Ok(()) => api.submit_pack(&id).await.map(|_| ()),
                Err(failure) => Err(failure),
            };
            self.work.set(None);
            match answer {
                Ok(()) => ondone.call(()),
                Err(failure) => self.fail(&failure),
            }
        });
    }
}

/// The window for one pack. Without `pack` it is a new one.
#[component]
pub(super) fn Editor(
    #[props(!optional)] pack: Option<PackId>,
    onsubmit: Callback<()>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let api = use_api();
    let host = use_host();
    let layers = use_layers();
    let max_mb = use_max_size();
    let title = texts.get(if pack.is_some() {
        "chat:stickers.editPack"
    } else {
        "chat:stickers.createPack"
    });
    let bench = use_hook(|| Bench {
        keeper: Keeper::here(),
        layers,
        host: CopyValue::new(host),
        api,
        texts,
        max_mb,
        id: Signal::new(None),
        name: Signal::new(String::new()),
        description: Signal::new(String::new()),
        items: Signal::new(Vec::new()),
        stage: Signal::new(PackStatus::Draft),
        work: Signal::new(None),
        problem: Signal::new(String::new()),
    });
    use_hook(move || {
        if let Some(pack) = pack {
            bench.load(pack);
        }
    });

    let is_busy = bench.work.read().is_some();
    let is_submitting = *bench.work.read() == Some(Work::Submitting);
    let can_submit = !bench.is_locked() && !bench.items.read().is_empty();
    rsx! {
        Frame {
            name: title.clone(),
            class: "max-w-lg max-h-[90vh] overflow-hidden",
            is_busy,
            onclose,
            div { class: "flex items-center justify-between px-6 py-4 border-b border-border-soft",
                h3 { class: "text-base font-semibold text-txt-primary", {title} }
                Leave { is_off: is_busy, onclick: onclose }
            }
            div { class: "flex-1 min-h-0 overflow-y-auto px-6 py-4 space-y-4 scrollbar-thin",
                if !bench.problem.read().is_empty() {
                    div {
                        role: "alert",
                        class: "p-3 rounded-xl bg-accent-rose/10 border border-accent-rose/20 text-xs text-txt-danger",
                        "{bench.problem}"
                    }
                }
                Words { bench }
                Items { bench }
            }
            div { class: "flex items-center justify-end gap-2.5 px-6 py-4 border-t border-border-soft bg-surface-base/40",
                button {
                    r#type: "button",
                    disabled: is_busy,
                    class: "sticker-secondary-button",
                    onclick: move |_| {
                        if !is_busy {
                            onclose.call(());
                        }
                    },
                    {texts.get("common:actions.cancel")}
                }
                button {
                    r#type: "button",
                    disabled: !can_submit,
                    class: "sticker-primary-button",
                    onclick: move |_| {
                        bench
                            .submit(
                                Callback::new(move |()| {
                                    onsubmit.call(());
                                    onclose.call(());
                                }),
                            );
                    },
                    if is_submitting {
                        span { class: "sticker-spinner" }
                    } else {
                        {texts.get("chat:stickers.submitReview")}
                    }
                }
            }
        }
    }
}

/// What it is called and about.
#[component]
fn Words(bench: Bench) -> Element {
    let texts = use_texts();
    let is_off = bench.is_locked();
    let (mut name, mut description) = (bench.name, bench.description);
    rsx! {
        div {
            label { class: "block text-xs font-medium text-txt-secondary mb-1.5",
                {texts.get("chat:stickers.packName")}
                " *"
            }
            NameField {
                value: name(),
                most: STICKER_NAME_MAX,
                label: texts.get("chat:stickers.packName"),
                class: "input-standard w-full text-sm",
                is_off,
                onchange: move |text| name.set(text),
            }
        }
        div {
            label { class: "block text-xs font-medium text-txt-secondary mb-1.5",
                {texts.get("chat:stickers.packDesc")}
            }
            NameField {
                value: description(),
                most: PACK_DESCRIPTION_MAX,
                rows: 2,
                label: texts.get("chat:stickers.packDesc"),
                class: "input-standard w-full text-sm py-2 resize-none",
                is_off,
                onchange: move |text| description.set(text),
            }
        }
    }
}

#[component]
fn Items(bench: Bench) -> Element {
    let texts = use_texts();
    let is_locked = bench.is_locked();
    let items = bench.items.read();
    let has = items.len();
    let most = Scope::Store.max_items();
    let is_off = is_locked || room(has) == 0;
    rsx! {
        div {
            div { class: "flex items-center justify-between mb-2",
                span { class: "text-xs font-medium text-txt-secondary",
                    {texts.get("chat:stickers.packs")}
                    " ({has}/{most})"
                }
                if has > 0 {
                    button {
                        r#type: "button",
                        disabled: is_off,
                        class: "sticker-secondary-button text-xs",
                        onclick: move |_| {
                            if !is_off {
                                bench.choose();
                            }
                        },
                        "+ "
                        {texts.get("chat:stickers.addMore")}
                    }
                }
            }
            if has > 0 {
                div { class: "max-h-56 overflow-y-auto scrollbar-thin",
                    div { class: "grid grid-cols-4 gap-2.5 p-1",
                        for item in items.iter().cloned() {
                            Tile { key: "{item.id}", bench, item }
                        }
                    }
                }
            } else {
                Empty { bench }
            }
        }
    }
}

/// Where the first pictures are dropped.
#[component]
fn Empty(bench: Bench) -> Element {
    let texts = use_texts();
    let held = use_held();
    rsx! {
        button {
            r#type: "button",
            disabled: bench.is_locked(),
            class: "sticker-dropzone cursor-pointer",
            class: if held.is_over() { "sticker-dropzone-active" },
            onclick: move |_| bench.choose(),
            ondragenter: move |event| held.enter(&event),
            ondragover: move |event| held.over(&event),
            ondragleave: move |_| held.leave(),
            ondrop: move |event| {
                let files = held.drop(&event);
                bench.keeper.spawn(bench.add(files));
            },
            Drawn { shape: UP, size: 32, line: 1.5, class: "text-txt-tertiary" }
            div { class: "text-center",
                p { class: "text-xs font-medium text-txt-primary", {texts.get("chat:stickers.dropImage")} }
                p { class: "text-[11px] text-txt-tertiary mt-0.5", {texts.get("chat:stickers.limits")} }
            }
        }
    }
}

#[component]
fn Tile(bench: Bench, item: PackItem) -> Element {
    let texts = use_texts();
    let id = item.id.clone();
    rsx! {
        div {
            title: "{item.name}",
            class: "group relative aspect-square rounded-xl bg-surface-base/60 border border-border-soft p-2 flex flex-col items-center justify-center overflow-hidden",
            img {
                src: small(&item.token),
                alt: "{item.name}",
                class: "w-full h-full object-contain pointer-events-none",
            }
            button {
                r#type: "button",
                disabled: bench.is_locked(),
                "aria-label": texts.get("chat:stickers.remove"),
                class: "sticker-remove-button opacity-0 group-hover:opacity-100 transition-opacity touch-hit touch:opacity-100",
                onclick: move |_| bench.remove(id.clone()),
                Drawn { shape: CROSS, size: 12, line: 2.5 }
            }
            span { class: "absolute bottom-1 inset-x-1 truncate text-center text-[10px] text-txt-tertiary bg-surface-base/80 px-1 rounded",
                {item.name.clone()}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::room;

    #[test]
    fn a_pack_of_the_store_has_a_hundred_places() {
        assert_eq!(room(0), 100);
        assert_eq!(room(99), 1);
        assert_eq!(room(100), 0);
    }
}
