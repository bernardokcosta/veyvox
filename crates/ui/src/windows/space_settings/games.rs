use dioxus::prelude::*;
use veyvox_client::api::Failure;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::games::{GameStatus, SpaceGame};

use crate::{account::use_api, games::GameIcon, parts::Toggle, texts::use_texts};

/// Which games can be played in it.
#[component]
pub(super) fn Games(space: SpaceId) -> Element {
    let texts = use_texts();
    let account = use_api();
    let mut games = use_signal(|| None::<Vec<SpaceGame>>);
    let mut not_loaded = use_signal(|| None::<Failure>);
    let mut failure = use_signal(|| None::<Failure>);
    let load = move || async move {
        let Some(api) = account.peek().clone() else {
            return;
        };
        not_loaded.set(None);
        match api.games_of_space(space).await {
            Ok(list) => games.set(Some(list)),
            Err(why) => not_loaded.set(Some(why)),
        }
    };
    use_future(load);
    let put = use_callback(move |answer: SpaceGame| {
        if let Some(games) = &mut *games.write()
            && let Some(known) = games.iter_mut().find(|it| it.game.id == answer.game.id)
        {
            *known = answer;
        }
    });
    rsx! {
        section { class: "space-y-5",
            div {
                h2 { class: "text-lg font-semibold text-txt-primary", {texts.get("spaces:settings.games.title")} }
                p { class: "text-xs text-txt-tertiary mt-1", {texts.get("spaces:settings.games.description")} }
            }
            if let Some(failure) = failure() {
                div {
                    role: "alert",
                    class: "rounded-lg bg-accent-rose/10 border border-accent-rose/25 px-3 py-2 text-xs text-txt-danger",
                    {texts.failure(&failure)}
                }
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
                        class: "px-3 py-1.5 text-sm text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08] rounded-lg transition-colors touch:min-h-10",
                        onclick: move |_| {
                            spawn(load());
                        },
                        {texts.get("common:actions.tryAgain")}
                    }
                }
            } else if let Some(list) = games() {
                if list.is_empty() {
                    div { class: "rounded-xl bg-tint/[0.02] border border-tint/[0.05] p-6 text-center space-y-1",
                        div { class: "text-sm font-medium text-txt-secondary", {texts.get("spaces:settings.games.empty")} }
                        p { class: "text-xs text-txt-tertiary", {texts.get("spaces:settings.games.emptyHint")} }
                    }
                }
                div { class: "space-y-3",
                    for offered in list {
                        Row {
                            key: "{offered.game.id}",
                            space,
                            offered,
                            onchange: put,
                            onfailure: move |why| failure.set(why),
                        }
                    }
                }
            } else {
                div { class: "text-sm text-txt-tertiary", {texts.get("common:states.loading")} }
            }
        }
    }
}

#[component]
fn Row(
    space: SpaceId,
    offered: SpaceGame,
    onchange: Callback<SpaceGame>,
    /// Why it was not switched, or `None` before something else is tried.
    onfailure: Callback<Option<Failure>>,
) -> Element {
    let texts = use_texts();
    let account = use_api();
    let mut is_busy = use_signal(|| false);
    let SpaceGame {
        game,
        enabled,
        status,
        ..
    } = offered;
    let id = game.id;
    let switch = move |is_on: bool| {
        let Some(api) = account.peek().clone() else {
            return;
        };
        let id = id.clone();
        is_busy.set(true);
        onfailure.call(None);
        spawn(async move {
            let answer = api.set_game_enabled(space, &id, is_on).await;
            is_busy.set(false);
            match answer {
                Ok(game) => onchange.call(game),
                Err(failure) => onfailure.call(Some(failure)),
            }
        });
    };
    let players = texts.fill(
        "spaces:settings.games.playersRange",
        &[("min", &game.min_players), ("max", &game.max_players)],
    );
    rsx! {
        div { class: "rounded-xl bg-tint/[0.025] border border-tint/[0.06] p-4 flex items-start gap-3.5",
            GameIcon { address: game.icon_url, name: game.name.clone() }
            div { class: "flex-1 min-w-0",
                div { class: "flex flex-wrap items-center gap-2",
                    span { class: "text-sm font-semibold text-txt-primary truncate", {game.name.clone()} }
                    span { class: "glass-pill px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-secondary",
                        "v{game.version}"
                    }
                    if status != GameStatus::Installed {
                        span { class: "px-2 py-0.5 rounded-full text-[11px] font-medium bg-accent-amber/15 text-accent-amber",
                            {texts.get("spaces:settings.games.unavailable")}
                        }
                    }
                }
                if !game.description.is_empty() {
                    p { class: "text-xs text-txt-secondary mt-1", {game.description} }
                }
                div { class: "text-[11px] text-txt-tertiary mt-1.5", {players} }
            }
            div { class: "pt-0.5 flex-shrink-0",
                Toggle {
                    is_on: enabled,
                    is_off_limits: is_busy(),
                    name: texts.fill("spaces:settings.games.toggleAria", &[("name", &game.name)]),
                    onchange: switch,
                }
            }
        }
    }
}
