//! The games of the server.

mod access;
mod card;
mod install;

use dioxus::prelude::*;
use veyvox_client::api::Failure;
use veyvox_protocol::games::InstalledGame;

use self::{card::Card, install::Install};
use super::parts::QUIET;
use crate::{
    account::use_api,
    layers::Confirm,
    parts::{Tone, use_toasts},
    texts::use_texts,
};

/// Puts a game in the place of what it was, or at the end.
fn put(games: &mut Vec<InstalledGame>, game: InstalledGame) {
    match games.iter_mut().find(|known| known.id == game.id) {
        Some(known) => *known = game,
        None => games.push(game),
    }
}

/// Something went wrong with a game.
#[component]
fn Alert(text: String) -> Element {
    rsx! {
        div {
            role: "alert",
            class: "rounded-lg bg-accent-rose/10 border border-accent-rose/25 px-3 py-2 text-xs text-txt-danger break-words",
            {text}
        }
    }
}

#[component]
pub(super) fn Games() -> Element {
    let texts = use_texts();
    let account = use_api();
    let mut games = use_signal(|| None::<Vec<InstalledGame>>);
    let mut not_loaded = use_signal(|| None::<Failure>);
    let mut failure = use_signal(|| None::<Failure>);
    let mut to_remove = use_signal(|| None::<InstalledGame>);
    let mut is_removing = use_signal(|| false);
    let load = move || async move {
        let Some(api) = account.peek().clone() else {
            return;
        };
        not_loaded.set(None);
        match api.installed_games().await {
            Ok(list) => games.set(Some(list)),
            Err(why) => not_loaded.set(Some(why)),
        }
    };
    use_future(load);
    let keep = use_callback(move |game| put(games.write().get_or_insert_default(), game));
    let toasts = use_toasts();
    let remove = move |()| {
        let (Some(api), Some(game)) = (account.peek().clone(), to_remove.peek().clone()) else {
            return;
        };
        is_removing.set(true);
        failure.set(None);
        spawn(async move {
            match api.remove_game(&game.id).await {
                Ok(()) => {
                    if let Some(games) = &mut *games.write() {
                        games.retain(|known| known.id != game.id);
                    }
                    let name = [("name", &game.name as &dyn std::fmt::Display)];
                    let text = texts.fill("admin:games.actions.removedToast", &name);
                    toasts.show(Tone::Success, text);
                }
                Err(why) => failure.set(Some(why)),
            }
            is_removing.set(false);
            to_remove.set(None);
        });
    };
    rsx! {
        div { class: "space-y-5",
            div {
                h2 { class: "text-lg font-semibold text-txt-primary", {texts.get("admin:games.title")} }
                p { class: "text-xs text-txt-tertiary mt-1", {texts.get("admin:games.description")} }
            }
            Install { ondone: keep }
            if let Some(failure) = failure() {
                Alert { text: texts.failure(&failure) }
            }
            div { class: "space-y-2.5",
                div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider",
                    {texts.get("admin:games.list.heading")}
                }
                if let Some(why) = not_loaded() {
                    div { class: "space-y-3",
                        div {
                            role: "alert",
                            class: "rounded-lg bg-accent-rose/10 border border-accent-rose/25 p-3 text-sm text-txt-danger",
                            {texts.failure(&why)}
                        }
                        button {
                            r#type: "button",
                            class: QUIET,
                            onclick: move |_| {
                                spawn(load());
                            },
                            {texts.get("common:actions.tryAgain")}
                        }
                    }
                } else if let Some(list) = games() {
                    if list.is_empty() {
                        div { class: "rounded-xl bg-tint/[0.02] border border-tint/[0.05] p-6 text-center space-y-1",
                            div { class: "text-sm font-medium text-txt-secondary", {texts.get("admin:games.list.empty")} }
                            p { class: "text-xs text-txt-tertiary", {texts.get("admin:games.list.emptyHint")} }
                        }
                    }
                    div { class: "space-y-3",
                        for game in list {
                            Card {
                                key: "{game.id}",
                                game,
                                is_off_limits: is_removing(),
                                onchange: keep,
                                onfailure: move |why| failure.set(why),
                                onremove: move |game| to_remove.set(Some(game)),
                            }
                        }
                    }
                } else {
                    div { class: "text-sm text-txt-tertiary", {texts.get("common:states.loading")} }
                }
            }
            if let Some(game) = to_remove() {
                Confirm {
                    title: texts.fill("admin:games.removeDialog.title", &[("name", &game.name)]),
                    label: texts.get("admin:games.removeDialog.confirm"),
                    is_busy: is_removing(),
                    onconfirm: remove,
                    onclose: move |()| to_remove.set(None),
                    {texts.fill("admin:games.removeDialog.description", &[("name", &game.name)])}
                }
            }
        }
    }
}
