use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::ItemId;
use veyvox_locale::DateStyle;
use veyvox_protocol::{AuthorId, Bookmark, BookmarkStatus, FileState, is_sticker};

use crate::{
    account::use_view,
    layers::{Dialog, OnPhone, Width},
    parts::{Avatar, Icon, shapes},
    people::use_people,
    place::Place,
    text::emoji::with_emojis_in_source,
    texts::use_texts,
    windows::use_windows,
};

/// How far the list is.
#[derive(Debug, Clone, Default, PartialEq)]
struct List {
    bookmarks: Vec<Bookmark>,
    /// Where the next page begins.
    next: Option<String>,
    is_loading: bool,
    was_asked: bool,
}

/// Where the message is.
fn place(bookmark: &Bookmark) -> Place {
    match bookmark.space_id {
        Some(space) => Place::Space(space, Some(bookmark.channel_id)),
        None => Place::Home(Some(bookmark.channel_id)),
    }
}

/// The bookmarks as a window.
#[component]
pub(in super::super) fn Bookmarks() -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let close = use_callback(move |()| windows.close());
    rsx! {
        Dialog { title: texts.get("bookmarks:title"), width: Width::Roomy, on_phone: OnPhone::Full, onclose: close,
            div { class: "-m-4", BookmarkList { onleave: close } }
        }
    }
}

/// Messages that somebody wants to find again.
#[component]
pub(crate) fn BookmarkList(
    /// Somebody goes to one of them.
    onleave: Callback<()>,
) -> Element {
    let texts = use_texts();
    let people = use_people();
    let mut list = use_signal(List::default);
    let mut removing = use_signal(BTreeSet::<ItemId>::new);
    let load = move || {
        let Some(api) = people.desk.account.peek().clone() else {
            return;
        };
        let next = list.peek().next.clone();
        list.write().is_loading = true;
        spawn(async move {
            let page = api.bookmarks(next.as_deref()).await;
            let mut list = list.write();
            list.is_loading = false;
            list.was_asked = true;
            // What is shown stays when more of it cannot be had.
            if let Ok(page) = page {
                list.bookmarks.extend(page.items);
                list.next = page.next_cursor;
            }
        });
    };
    use_hook(move || {
        let mut load = load;
        load();
    });
    let open = move |bookmark: Bookmark| {
        people.go_to_message(place(&bookmark), bookmark.message_id);
        onleave.call(());
    };
    let remove = move |bookmark: Bookmark| {
        let Some(api) = people.desk.account.peek().clone() else {
            return;
        };
        let id = bookmark.id;
        removing.write().insert(id);
        spawn(async move {
            match api
                .bookmark(bookmark.kind, bookmark.message_id, false)
                .await
            {
                Ok(()) => list.write().bookmarks.retain(|it| it.id != id),
                Err(failure) => {
                    let reason = texts.failure(&failure);
                    people
                        .toasts
                        .warn(texts.fill("bookmarks:toast.removeFailed", &[("reason", &reason)]));
                }
            }
            removing.write().remove(&id);
        });
    };
    let shown = list.read();
    rsx! {
        div { class: "flex flex-col",
            if shown.bookmarks.is_empty() && !shown.was_asked {
                div { class: "p-6 text-center text-ui-label text-txt-tertiary", {texts.get("bookmarks:list.loading")} }
            } else if shown.bookmarks.is_empty() {
                div { class: "p-8 text-center",
                    div { class: "text-ui-body text-txt-secondary", {texts.get("bookmarks:list.empty")} }
                    div { class: "mt-1 text-ui-caption text-txt-tertiary", {texts.get("bookmarks:list.emptyHint")} }
                }
            }
            for bookmark in shown.bookmarks.iter() {
                Row {
                    key: "{bookmark.id}",
                    bookmark: bookmark.clone(),
                    is_busy: removing.read().contains(&bookmark.id),
                    onopen: open,
                    onremove: move |bookmark| {
                        let mut remove = remove;
                        remove(bookmark);
                    },
                }
            }
            if shown.next.is_some() {
                button {
                    r#type: "button",
                    class: "mx-3 my-3 py-2 rounded text-ui-label text-accent-primary hover:bg-interactive-hover disabled:opacity-50 transition-colors touch:min-h-10",
                    disabled: shown.is_loading,
                    onclick: move |_| {
                        let mut load = load;
                        load();
                    },
                    {texts.get(if shown.is_loading { "bookmarks:list.loading" } else { "bookmarks:list.showMore" })}
                }
            }
        }
    }
}

/// How its author looks now.
#[derive(Debug, Clone, PartialEq)]
struct Author {
    name: String,
    picture: Option<String>,
    color: Option<String>,
}

impl Author {
    fn of(world: &World, id: &AuthorId) -> Option<Self> {
        let AuthorId::Account(id) = id else {
            return None;
        };
        world.person(*id).map(|person| Self {
            name: person.shown_name().to_owned(),
            picture: person.avatar.clone(),
            color: person.avatar_color.clone(),
        })
    }
}

#[component]
fn Row(
    bookmark: ReadSignal<Bookmark>,
    is_busy: bool,
    onopen: Callback<Bookmark>,
    onremove: Callback<Bookmark>,
) -> Element {
    let texts = use_texts();
    let author = use_view(move |world| Author::of(world, &bookmark.read().author_id)).flatten();
    let shown = bookmark.read();
    let author = author.unwrap_or_else(|| Author {
        name: shown.author_name.clone(),
        picture: None,
        color: None,
    });
    // Its colours follow from it.
    let author_key = match &shown.author_id {
        AuthorId::Account(id) => id.to_string(),
        AuthorId::Webhook(id) => id.clone(),
    };
    let label = texts.fill("bookmarks:list.open", &[("name", &author.name)]);
    let around = [&shown.space_name, &shown.channel_name];
    let around: Vec<&str> = around.into_iter().flatten().map(String::as_str).collect();
    let content = shown.content.as_deref().unwrap_or_default();
    let text = if is_sticker(content) {
        texts.get("chat:stickers.sticker")
    } else {
        with_emojis_in_source(content)
    };
    let status = match shown.status {
        BookmarkStatus::Ok => None,
        BookmarkStatus::Edited => Some(("edited", "bg-accent-amber/10 text-accent-amber")),
        BookmarkStatus::Deleted => Some(("deleted", "bg-accent-rose/10 text-accent-rose")),
        BookmarkStatus::Unavailable => {
            Some(("unavailable", "bg-accent-amber/10 text-accent-amber"))
        }
    };
    rsx! {
        div { class: "relative flex items-start gap-3 px-3 py-3 hover:bg-interactive-hover transition-colors",
            button {
                r#type: "button",
                class: "flex-1 min-w-0 flex items-start gap-3 text-left",
                "aria-label": label,
                onclick: move |_| {
                    let bookmark = bookmark.peek().clone();
                    onopen.call(bookmark);
                },
                div { class: "flex-shrink-0 mt-0.5",
                    Avatar {
                        picture: author.picture,
                        name: author.name.clone(),
                        id: author_key,
                        color: author.color,
                        size: 36,
                    }
                }
                div { class: "flex-1 min-w-0",
                    div { class: "flex items-baseline gap-2",
                        span { class: "text-ui-body font-semibold text-txt-primary truncate", {author.name} }
                        span { class: "text-ui-caption text-txt-tertiary flex-shrink-0",
                            {texts.date(shown.message_created_at, DateStyle::DateTime)}
                        }
                    }
                    if !around.is_empty() {
                        div { class: "text-ui-caption text-txt-tertiary truncate", {around.join(" · ")} }
                    }
                    if let Some((status, color)) = status {
                        div { class: "inline-block mt-1 px-1.5 py-0.5 rounded text-ui-caption {color}",
                            {texts.get(&format!("bookmarks:status.{status}"))}
                        }
                    }
                    if !text.is_empty() {
                        div { class: "mt-1 text-ui-label text-txt-secondary leading-[1.4] line-clamp-4 whitespace-pre-wrap break-words",
                            {text}
                        }
                    }
                    if !shown.attachments.is_empty() {
                        div { class: "mt-1 space-y-0.5",
                            for file in shown.attachments.iter() {
                                div {
                                    key: "{file.id}",
                                    class: "flex items-center gap-1.5 text-ui-caption text-txt-tertiary min-w-0",
                                    span { class: "truncate", {file.original_name.clone()} }
                                    span { class: "flex-shrink-0",
                                        {texts.bytes(u64::try_from(file.size).unwrap_or_default())}
                                    }
                                    if file.state == FileState::Gone {
                                        span { class: "flex-shrink-0 text-accent-amber",
                                            {texts.get("bookmarks:attachment.gone")}
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            button {
                r#type: "button",
                title: texts.get("bookmarks:list.remove"),
                class: "flex-shrink-0 p-1.5 rounded text-accent-primary hover:bg-interactive-hover disabled:opacity-50 transition-colors touch-hit",
                disabled: is_busy,
                onclick: move |_| {
                    let bookmark = bookmark.peek().clone();
                    onremove.call(bookmark);
                },
                Icon { shape: shapes::BOOKMARKED, size: 18 }
            }
        }
    }
}
