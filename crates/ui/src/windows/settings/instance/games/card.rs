use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_client::api::{Answer, Failure};
use veyvox_protocol::games::{Decisions, GameChange, GameStatus, InstalledGame};

use super::{
    Alert,
    access::{DirectSwitch, Permissions},
};
use crate::{
    account::use_api,
    games::GameIcon,
    parts::{Spinner, Toggle, Tone, use_toasts},
    texts::use_texts,
};

const BUTTON: &str = "px-2.5 py-1.5 rounded-lg text-xs font-medium transition-colors disabled:opacity-50 touch:min-h-10";
const QUIET: &str = "text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08]";

/// How a game stands: what it says, and in which colours.
const fn standing(game: &InstalledGame) -> (&'static str, &'static str) {
    if game.disabled {
        return (
            "admin:games.status.disabled",
            "bg-tint/[0.06] text-txt-tertiary",
        );
    }
    match game.status {
        GameStatus::Installed => (
            "admin:games.status.installed",
            "bg-status-online/15 text-status-online",
        ),
        GameStatus::Installing => (
            "admin:games.status.installing",
            "bg-accent-amber/15 text-accent-amber",
        ),
        GameStatus::Error => (
            "admin:games.status.error",
            "bg-accent-rose/15 text-accent-rose",
        ),
    }
}

/// Another version of a game.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Turn {
    /// The newest one, if it asks for nothing new.
    Update,
    /// The one that waits, with what it asks for.
    Approve,
    /// The one before.
    Back,
}

/// What to say after somebody asked for another version. While the game waits for a yes,
/// the card says it.
fn outcome(
    turn: &Turn,
    before: &InstalledGame,
    after: &InstalledGame,
) -> Option<(Tone, &'static str)> {
    if *turn == Turn::Back {
        return Some((Tone::Success, "admin:games.actions.rolledBackToast"));
    }
    if after.pending_update.is_some() {
        return None;
    }
    Some(if after.version == before.version {
        (Tone::Info, "admin:games.actions.upToDateToast")
    } else {
        (Tone::Success, "admin:games.actions.updatedToast")
    })
}

#[component]
pub(super) fn Card(
    game: InstalledGame,
    /// A game is being removed.
    is_off_limits: bool,
    onchange: Callback<InstalledGame>,
    /// Why something was not done, or `None` before something else is tried.
    onfailure: Callback<Option<Failure>>,
    onremove: Callback<InstalledGame>,
) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let account = use_api();
    let mut is_updating = use_signal(|| false);
    let mut is_saving = use_signal(|| false);
    let known = use_memo(use_reactive!(|game| game));

    let turn = use_callback(move |turn: Turn| {
        let Some(api) = account.peek().clone() else {
            return;
        };
        is_updating.set(true);
        onfailure.call(None);
        spawn(async move {
            let before = known.peek().clone();
            let approved = match (&turn, &before.pending_update) {
                (Turn::Approve, Some(pending)) => pending.permissions.clone(),
                _ => BTreeSet::default(),
            };
            let answer: Answer<InstalledGame> = match turn {
                Turn::Back => api.roll_back_game(&before.id).await,
                Turn::Update | Turn::Approve => api.update_game(&before.id, &approved).await,
            };
            is_updating.set(false);
            match answer {
                Ok(after) => {
                    if let Some((tone, key)) = outcome(&turn, &before, &after) {
                        let text =
                            texts.fill(key, &[("name", &after.name), ("version", &after.version)]);
                        toasts.show(tone, text);
                    }
                    onchange.call(after);
                }
                Err(failure) => onfailure.call(Some(failure)),
            }
        });
    });
    let save = use_callback(move |change: GameChange| {
        let Some(api) = account.peek().clone() else {
            return;
        };
        is_saving.set(true);
        onfailure.call(None);
        spawn(async move {
            let answer = api.change_game(&known.peek().id, &change).await;
            is_saving.set(false);
            match answer {
                Ok(after) => onchange.call(after),
                Err(failure) => onfailure.call(Some(failure)),
            }
        });
    });

    let game = known();
    let is_still = is_updating() || is_off_limits;
    let (standing_name, standing_class) = standing(&game);
    let problem = game
        .last_error
        .clone()
        .filter(|text| game.status == GameStatus::Error && !text.is_empty());
    let players = texts.fill(
        "admin:games.list.playersRange",
        &[("min", &game.min_players), ("max", &game.max_players)],
    );
    // Nothing else that a version can contain means something in an address.
    let version = game.version.replace('+', "%2B");
    let icon = format!("/api/games/{}/icon?v={version}", game.id);
    rsx! {
        div { class: "rounded-xl bg-tint/[0.025] border border-tint/[0.06] p-4 space-y-3",
            div { class: "flex items-start gap-3",
                GameIcon { address: icon, name: game.name.clone() }
                div { class: "flex-1 min-w-0",
                    div { class: "flex flex-wrap items-center gap-2",
                        span { class: "text-sm font-semibold text-txt-primary truncate", {game.name.clone()} }
                        span { class: "glass-pill px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-secondary",
                            "v{game.version}"
                        }
                        span { class: "px-2 py-0.5 rounded-full text-[11px] font-medium {standing_class}",
                            {texts.get(standing_name)}
                        }
                    }
                    div { class: "flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-txt-tertiary mt-0.5",
                        span { {texts.fill("admin:games.list.byAuthor", &[("author", &game.author)])} }
                        span { "·" }
                        span { {players} }
                    }
                    if !game.description.is_empty() {
                        p { class: "text-xs text-txt-secondary mt-1.5", {game.description.clone()} }
                    }
                    div {
                        class: "text-[11px] font-mono text-txt-tertiary truncate mt-1.5",
                        title: game.manifest_url.clone(),
                        {game.manifest_url.clone()}
                    }
                }
                div { class: "flex items-center gap-1.5 flex-shrink-0",
                    button {
                        r#type: "button",
                        class: "inline-flex items-center gap-1.5 {BUTTON} {QUIET}",
                        disabled: is_still,
                        onclick: move |_| turn.call(Turn::Update),
                        if is_updating() {
                            Spinner { size: 12 }
                        }
                        span {
                            {texts.get(if is_updating() { "admin:games.actions.updating" } else { "admin:games.actions.update" })}
                        }
                    }
                    button {
                        r#type: "button",
                        class: "{BUTTON} text-txt-danger hover:bg-accent-rose/15",
                        disabled: is_still,
                        onclick: move |_| onremove.call(known()),
                        {texts.get("admin:games.actions.remove")}
                    }
                }
            }
            if let Some(text) = problem {
                Alert { text }
            }
            if let Some(pending) = game.pending_update.clone() {
                div { class: "rounded-lg bg-accent-amber/10 border border-accent-amber/20 px-3 py-2 text-xs text-txt-secondary space-y-2",
                    div { {texts.fill("admin:games.pending.message", &[("version", &pending.version)])} }
                    Permissions { permissions: pending.permissions }
                    button {
                        r#type: "button",
                        class: "{BUTTON} text-txt-primary bg-tint/[0.06] hover:bg-tint/[0.1]",
                        disabled: is_still,
                        onclick: move |_| turn.call(Turn::Approve),
                        {texts.get("admin:games.pending.approve")}
                    }
                }
            }
            div { class: "pt-2.5 border-t border-tint/[0.05] space-y-2.5",
                Switch {
                    label: "enabled",
                    game: game.name.clone(),
                    is_on: !game.disabled,
                    is_off_limits: is_saving(),
                    onchange: move |is_on: bool| {
                        save.call(GameChange { disabled: Some(!is_on), ..GameChange::default() });
                    },
                }
                Switch {
                    label: "autoUpdate",
                    game: game.name.clone(),
                    is_on: game.auto_update,
                    is_off_limits: is_saving(),
                    onchange: move |is_on| {
                        save.call(GameChange { auto_update: Some(is_on), ..GameChange::default() });
                    },
                }
                Switch {
                    label: "enabledByDefault",
                    game: game.name.clone(),
                    is_on: game.enabled_by_default,
                    is_off_limits: is_saving(),
                    onchange: move |is_on| {
                        save.call(GameChange { enabled_by_default: Some(is_on), ..GameChange::default() });
                    },
                }
                for offered in game.optional_permissions.clone() {
                    DirectSwitch {
                        key: "{offered.permission:?}",
                        name: game.name.clone(),
                        is_allowed: offered.allowed,
                        is_undecided: offered.undecided,
                        is_off_limits: is_saving(),
                        onchange: move |is_on| {
                            save.call(GameChange {
                                optional_permissions: Some(Decisions::from([(offered.permission, is_on)])),
                                ..GameChange::default()
                            });
                        },
                    }
                }
                if let Some(version) = &game.previous_version {
                    button {
                        r#type: "button",
                        class: "{BUTTON} {QUIET}",
                        disabled: is_still,
                        onclick: move |_| turn.call(Turn::Back),
                        {texts.fill("admin:games.actions.rollback", &[("version", version)])}
                    }
                }
            }
        }
    }
}

/// Something about a game that is on or off.
#[component]
fn Switch(
    label: &'static str,
    game: String,
    is_on: bool,
    is_off_limits: bool,
    onchange: Callback<bool>,
) -> Element {
    let texts = use_texts();
    let name = format!("admin:games.toggles.{label}Aria");
    rsx! {
        div { class: "flex items-center justify-between gap-3",
            span { class: "text-xs text-txt-secondary", {texts.get(&format!("admin:games.toggles.{label}"))} }
            Toggle {
                is_on,
                is_off_limits,
                name: texts.fill(&name, &[("name", &game)]),
                onchange,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn game(change: &serde_json::Value) -> InstalledGame {
        let mut game = json!({
            "id": "dice", "manifestUrl": "https://example.com/manifest.json", "name": "Dice",
            "version": "1.0.0", "description": "", "author": "Alice", "license": "MIT",
            "homepage": null, "minPlayers": 1, "maxPlayers": 4, "capabilities": {},
            "autoUpdate": true, "enabledByDefault": false, "status": "installed",
            "lastError": null, "installedAt": "", "updatedAt": "", "lastCheckedAt": null,
            "hasIcon": false, "hasCover": false, "disabled": false, "previousVersion": null,
            "permissions": [], "optionalPermissions": [], "pendingUpdate": null,
        });
        for (key, value) in change.as_object().unwrap() {
            game[key] = value.clone();
        }
        serde_json::from_value(game).unwrap()
    }

    #[test]
    fn a_game_that_is_off_says_so_whatever_else_is_wrong() {
        let off = game(&json!({ "disabled": true, "status": "error" }));

        assert_eq!(standing(&off).0, "admin:games.status.disabled");
        assert_eq!(
            standing(&game(&json!({ "status": "error" }))).0,
            "admin:games.status.error"
        );
    }

    #[test]
    fn it_is_said_what_an_update_came_to() {
        let before = game(&json!({}));
        let said = |turn: &Turn, after| outcome(turn, &before, &game(&after)).map(|(_, key)| key);
        let waiting = json!({ "pendingUpdate": { "version": "2.0.0", "permissions": [] } });

        assert_eq!(
            said(&Turn::Update, json!({ "version": "1.1.0" })),
            Some("admin:games.actions.updatedToast")
        );
        assert_eq!(
            said(&Turn::Update, json!({})),
            Some("admin:games.actions.upToDateToast")
        );
        assert_eq!(said(&Turn::Update, waiting), None);
        assert_eq!(
            said(&Turn::Back, json!({ "version": "0.9.0" })),
            Some("admin:games.actions.rolledBackToast")
        );
    }
}
