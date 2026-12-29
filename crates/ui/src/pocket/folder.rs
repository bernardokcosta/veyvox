use dioxus::prelude::*;
use veyvox_client::world::{arrangement::Arrangement, rail::Entry};
use veyvox_domain::ids::ItemId;

use super::{spaces::SpacePicture, use_pocket};
use crate::{
    account::use_view,
    frame::rail::{menus::Asked, moving::use_arrange, space::ShownSpace},
    layers::{Sheet, focus},
    texts::use_texts,
};

#[derive(Debug, Clone, PartialEq)]
struct Shown {
    name: Option<String>,
    color: Option<String>,
    spaces: Vec<ShownSpace>,
}

/// The spaces of a folder. Its name opens what can be done with it.
#[component]
pub(super) fn FolderSheet(
    id: ItemId,
    is_renaming: bool,
    onmenu: Callback<Asked>,
    onrenamed: Callback<()>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let pocket = use_pocket();
    let arrange = use_arrange();
    let shown = use_view(move |world| {
        let found = world.rail().into_iter().find_map(|entry| match entry {
            Entry::Folder(folder, spaces) if folder.id == id => Some((folder, spaces)),
            _ => None,
        });
        let (folder, spaces) = found?;
        Some(Shown {
            name: folder.name.clone(),
            color: folder.color.clone(),
            spaces: spaces
                .into_iter()
                .map(|it| ShownSpace::of(world, it))
                .collect(),
        })
    });
    let shown = shown.flatten();
    let is_gone = shown.is_none();
    use_effect(use_reactive!(|is_gone| {
        if is_gone {
            onclose.call(());
        }
    }));
    let Some(shown) = shown else {
        return rsx! {};
    };
    let name = shown
        .name
        .clone()
        .unwrap_or_else(|| texts.get("spaces:sidebar.folder.unnamed"));
    let color = shown.color.clone();
    let paint = color
        .as_deref()
        .unwrap_or("rgb(var(--text-tertiary))")
        .to_owned();
    let count = shown.spaces.len() as u64;
    let top = rsx! {
        div {
            class: "px-4 py-2 flex items-center gap-2",
            oncontextmenu: move |event| onmenu.call((id, color.clone(), event)),
            div { class: "w-5 h-5 rounded flex-shrink-0", style: "background:{paint}" }
            if is_renaming {
                NameField {
                    name: shown.name.clone().unwrap_or_default(),
                    onsave: move |name: String| {
                        arrange.call(Callback::new(move |now: Arrangement| now.renamed(id, &name)));
                        onrenamed.call(());
                    },
                }
            } else {
                h3 { class: "text-sm font-semibold text-txt-primary flex-1 truncate", {name.clone()} }
            }
            span { class: "text-xs text-txt-tertiary flex-shrink-0",
                {texts.count("spaces:sidebar.folder.spaceCount", count)}
            }
        }
    };
    rsx! {
        Sheet { name, class: "glass-modal", top, onclose,
            div { class: "px-2 py-1",
                for space in shown.spaces {
                    button {
                        key: "{space.id}",
                        r#type: "button",
                        class: "w-full flex items-center gap-3 px-3 py-2.5 touch:min-h-10 rounded-lg hover:bg-interactive-hover text-left transition-colors",
                        onclick: move |_| {
                            pocket.show_space(space.id);
                            onclose.call(());
                        },
                        div {
                            class: "w-8 h-8 rounded-lg overflow-hidden flex items-center justify-center flex-shrink-0",
                            style: space.background(),
                            SpacePicture { name: space.name.clone(), icon: space.icon.clone(), class: "text-xs" }
                        }
                        span { class: "text-sm text-txt-primary truncate", {space.name.clone()} }
                    }
                }
            }
        }
    }
}

/// Another name for the folder. Leaving the field keeps it, Escape does not.
#[component]
fn NameField(name: String, onsave: Callback<String>) -> Element {
    let texts = use_texts();
    let before = use_hook(|| name.clone());
    let mut written = use_signal(|| name);
    let mut is_done = use_signal(|| false);
    let mut save = move |name: String| {
        if !is_done.replace(true) {
            onsave.call(name);
        }
    };
    rsx! {
        input {
            class: "input-embedded text-sm font-semibold text-txt-primary flex-1 bg-transparent",
            "aria-label": texts.get("spaces:sidebar.folder.rename"),
            value: "{written}",
            onmounted: move |event| focus(&event),
            oninput: move |event| written.set(event.value()),
            onblur: move |_| save(written.peek().clone()),
            onkeydown: move |event| match event.key() {
                Key::Named(NamedKey::Enter) if !event.is_composing() => save(written.peek().clone()),
                Key::Named(NamedKey::Escape) => save(before.clone()),
                _ => {}
            },
        }
    }
}
