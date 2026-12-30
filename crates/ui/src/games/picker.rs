use dioxus::prelude::*;
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::games::{AvailableGame, GameRoom};

use super::{
    Seat,
    arcade::use_arcade,
    phase_name,
    picture::{GamePicture, Gamepad},
};
use crate::{
    layers::{Dialog, Width},
    parts::{
        Icon,
        shapes::{CLOSE, GAMEPAD},
    },
    texts::use_texts,
    windows::use_windows,
};

/// How much of the id of a room stands for it when nobody is its host.
const SHORT_ID: usize = 6;
const MAIN: &str = "bg-accent-primary hover:bg-accent-primary-hover text-white font-semibold transition-colors disabled:opacity-50 touch:min-h-10";

/// Chooses a game, and one of its rooms if there are any. Whoever is in the call sees it.
#[component]
pub(crate) fn Games(channel: ConversationId) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let arcade = use_arcade();
    let mut chosen = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let mut has_failed = use_signal(|| false);
    // Whoever leaves the call plays nothing in it.
    use_effect(move || {
        if arcade.channel() != Some(channel) {
            windows.close();
        }
    });

    let create = use_callback(move |game: String| {
        if is_busy() {
            return;
        }
        is_busy.set(true);
        has_failed.set(false);
        spawn(async move {
            let answer = arcade.create(game).await;
            is_busy.set(false);
            match answer {
                Ok(()) => windows.close(),
                Err(failure) => {
                    tracing::warn!(?failure, "no room for a game");
                    has_failed.set(true);
                }
            }
        });
    });
    let choose = use_callback(move |game: String| {
        has_failed.set(false);
        let has_rooms = arcade
            .rooms()
            .peek()
            .iter()
            .any(|room| room.game_id == game);
        if has_rooms {
            chosen.set(Some(game));
        } else {
            create.call(game);
        }
    });

    let games = arcade.games()();
    let rooms = arcade.rooms()();
    let joined = arcade.seat()();
    let rooms_of = |id: &str| -> Vec<GameRoom> {
        let rooms = rooms.iter().filter(|room| room.game_id == id);
        rooms.cloned().collect()
    };
    let game = chosen().and_then(|id| arcade.game(&id));
    rsx! {
        Dialog { width: Width::Wider, onclose: move |()| windows.close(),
            Head {
                title: game.as_ref().map(|game| game.name.clone()),
                onback: move |()| {
                    chosen.set(None);
                    has_failed.set(false);
                },
                onclose: move |()| windows.close(),
            }
            if has_failed() {
                div {
                    role: "alert",
                    class: "mb-3 px-3 py-2 rounded-lg bg-accent-rose/15 text-txt-danger text-xs font-medium",
                    {texts.get("voice:games.createFailed")}
                }
            }
            if let Some(game) = game {
                div { class: "space-y-4",
                    p { class: "text-sm text-txt-secondary", {texts.get("voice:games.activeRoomsTitle")} }
                    ul { class: "space-y-2 max-h-72 overflow-y-auto scrollbar-thin pr-0.5",
                        for room in rooms_of(&game.id) {
                            Room {
                                key: "{room.room_id}",
                                is_joined: joined.as_ref().is_some_and(|seat| seat.is_in(&room)),
                                is_off_limits: is_busy(),
                                onjoin: move |room| {
                                    windows.close();
                                    arcade.sit(Seat::in_room(channel, &room));
                                },
                                room,
                            }
                        }
                    }
                    div { class: "pt-1 flex justify-end",
                        button {
                            r#type: "button",
                            class: "w-auto px-4 py-2.5 rounded-xl text-sm {MAIN}",
                            disabled: is_busy(),
                            onclick: move |_| create.call(game.id.clone()),
                            {
                                texts.get(
                                    if is_busy() {
                                        "voice:games.creatingRoom"
                                    } else {
                                        "voice:games.createNewRoom"
                                    },
                                )
                            }
                        }
                    }
                }
            } else if games.is_empty() {
                div { class: "py-10 px-4 text-center flex flex-col items-center gap-2.5",
                    div { class: "w-12 h-12 rounded-2xl glass flex items-center justify-center text-txt-tertiary",
                        Icon { shape: GAMEPAD, size: 24 }
                    }
                    p { class: "text-sm font-semibold text-txt-primary", {texts.get("voice:games.emptyTitle")} }
                    p { class: "text-xs text-txt-secondary max-w-sm leading-relaxed",
                        {texts.get("voice:games.emptyHint")}
                    }
                }
            } else {
                p { class: "text-sm text-txt-secondary mb-4", {texts.get("voice:games.chooseGame")} }
                ul { class: "grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-3 max-h-[calc(var(--app-vh)*60)] overflow-y-auto scrollbar-thin p-0.5",
                    for game in games {
                        li { key: "{game.id}",
                            Card {
                                room_count: rooms_of(&game.id).len(),
                                is_off_limits: is_busy(),
                                onchoose: choose,
                                game,
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Head(
    /// The game whose rooms are shown.
    #[props(!optional)]
    title: Option<String>,
    onback: Callback<()>,
    onclose: Callback<()>,
) -> Element {
    const BUTTON: &str = "shrink-0 rounded-full flex items-center justify-center hover:text-txt-primary hover:bg-interactive-hover transition-colors";
    let texts = use_texts();
    let is_in_game = title.is_some();
    rsx! {
        div { class: "flex items-center justify-between gap-3 mb-2",
            div { class: "flex items-center gap-2 min-w-0",
                if is_in_game {
                    button {
                        r#type: "button",
                        class: "w-8 h-8 touch:w-10 touch:h-10 text-txt-secondary {BUTTON}",
                        "aria-label": texts.get("common:actions.back"),
                        onclick: move |_| onback.call(()),
                        svg {
                            width: "18",
                            height: "18",
                            view_box: "0 0 24 24",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "2",
                            stroke_linecap: "round",
                            stroke_linejoin: "round",
                            path { d: "M15 18l-6-6 6-6" }
                        }
                    }
                }
                h2 { class: "text-xl font-semibold text-txt-primary truncate",
                    {title.unwrap_or_else(|| texts.get("voice:games.title"))}
                }
            }
            button {
                r#type: "button",
                class: "w-9 h-9 touch:w-10 touch:h-10 text-txt-tertiary {BUTTON}",
                "aria-label": texts.get("common:actions.close"),
                onclick: move |_| onclose.call(()),
                Icon { shape: CLOSE, size: 18 }
            }
        }
    }
}

#[component]
fn Room(
    room: GameRoom,
    is_joined: bool,
    is_off_limits: bool,
    onjoin: Callback<GameRoom>,
) -> Element {
    let texts = use_texts();
    let short: String = room.room_id.chars().take(SHORT_ID).collect();
    let name = room
        .host_name
        .clone()
        .unwrap_or_else(|| texts.fill("voice:games.roomFallbackName", &[("id", &short)]));
    let count = texts.fill(
        "voice:games.playerCount",
        &[("current", &room.player_count), ("max", &room.max_players)],
    );
    let phase = texts.get(phase_name(room.phase));
    rsx! {
        li { class: "glass rounded-xl p-3 flex items-center justify-between gap-3",
            div { class: "min-w-0 flex-1",
                div { class: "flex items-center gap-2 min-w-0",
                    span { class: "text-sm font-semibold text-txt-primary truncate", {name} }
                    span { class: "glass-pill px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-secondary shrink-0",
                        {phase}
                    }
                }
                p { class: "text-xs text-txt-tertiary mt-0.5", {count} }
            }
            button {
                r#type: "button",
                class: "shrink-0 px-3.5 py-2 rounded-lg text-xs {MAIN}",
                disabled: is_off_limits,
                onclick: move |_| onjoin.call(room.clone()),
                {texts.get(if is_joined { "voice:games.returnToGame" } else { "voice:games.joinRoom" })}
            }
        }
    }
}

#[component]
fn Card(
    game: AvailableGame,
    room_count: usize,
    is_off_limits: bool,
    onchoose: Callback<String>,
) -> Element {
    let texts = use_texts();
    let id = game.id;
    let players = if game.min_players == game.max_players {
        let count = u64::try_from(game.min_players).unwrap_or_default();
        texts.count("voice:games.playerCountExact", count)
    } else {
        texts.fill(
            "voice:games.playerRange",
            &[("min", &game.min_players), ("max", &game.max_players)],
        )
    };
    rsx! {
        button {
            r#type: "button",
            class: "group relative w-full text-left rounded-xl overflow-hidden bg-surface-channel border border-tint/[0.08] hover:border-accent-primary/70 transition-all duration-200 disabled:opacity-50 flex flex-col",
            disabled: is_off_limits,
            onclick: move |_| onchoose.call(id.clone()),
            div { class: "relative h-28 w-full bg-surface-base overflow-hidden",
                GamePicture {
                    address: game.cover_url,
                    class: "w-full h-full object-cover opacity-75 group-hover:scale-105 transition-transform duration-300",
                }
                div { class: "absolute inset-0 bg-gradient-to-t from-surface-channel via-surface-channel/35 to-transparent" }
                div { class: "absolute top-2.5 inset-x-2.5 flex items-center justify-between gap-2",
                    span { class: "glass-pill px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-primary",
                        {players}
                    }
                    if room_count > 0 {
                        span { class: "glass-pill inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11px] font-semibold text-accent-mint",
                            span { class: "w-1.5 h-1.5 rounded-full bg-accent-mint" }
                            {texts.count("voice:games.activeRoomsCount", room_count as u64)}
                        }
                    }
                }
            }
            div { class: "p-3 pt-2 flex items-start gap-2.5",
                div { class: "w-10 h-10 -mt-5 relative z-10 rounded-xl glass flex items-center justify-center shrink-0 overflow-hidden shadow-elevation-low",
                    GamePicture { address: game.icon_url, class: "w-full h-full object-cover", Gamepad {} }
                }
                div { class: "min-w-0 flex-1",
                    p { class: "text-sm font-semibold text-txt-primary truncate group-hover:text-accent-primary transition-colors",
                        {game.name}
                    }
                    // Two lines: the renderer cannot count them.
                    p { class: "text-xs text-txt-secondary mt-0.5 leading-snug max-h-[33px] overflow-hidden",
                        {game.description}
                    }
                }
            }
        }
    }
}
