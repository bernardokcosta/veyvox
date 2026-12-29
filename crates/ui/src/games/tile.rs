use dioxus::prelude::*;
use veyvox_protocol::games::{AvailableGame, GameRoom, Phase};

use super::{
    phase_name,
    picture::{GamePicture, Gamepad},
};
use crate::{parts::Icon, texts::use_texts};

/// Two people.
const PEOPLE: &str = "M16 11c1.66 0 2.99-1.34 2.99-3S17.66 5 16 5s-3 1.34-3 3 1.34 3 3 3zm-8 0c1.66 0 2.99-1.34 2.99-3S9.66 5 8 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5zm8 0c-.29 0-.62.02-.97.05 1.16.84 1.97 1.97 1.97 3.45V19h6v-2.5c0-2.33-4.67-3.5-7-3.5z";

/// A room of a game as one of the tiles of a call. It fills the place it gets.
#[component]
pub(crate) fn GameTile(
    room: GameRoom,
    /// The game, unless the space does not offer it any more.
    #[props(!optional)]
    game: Option<AvailableGame>,
    /// Whether one plays in it.
    is_joined: bool,
    onjoin: Callback<()>,
    onreturn: Callback<()>,
    onleave: Callback<()>,
) -> Element {
    const MAIN: &str = "min-h-8 px-3 py-1.5 rounded-lg bg-accent-primary hover:bg-accent-primary-hover text-white text-xs font-semibold transition-colors touch:min-h-10";
    let texts = use_texts();
    let own = |what: &str| format!("/api/games/{}/{what}", room.game_id);
    let (name, cover, icon) = match game {
        Some(game) => (game.name, game.cover_url, game.icon_url),
        None => (room.game_id.clone(), own("cover"), own("icon")),
    };
    let dot = match room.phase {
        Phase::Playing => "bg-accent-mint",
        Phase::Lobby => "bg-accent-primary",
        Phase::Finished => "bg-txt-tertiary",
    };
    let players = texts.fill(
        "voice:games.playerCount",
        &[("current", &room.player_count), ("max", &room.max_players)],
    );
    rsx! {
        div { class: "relative h-full w-full overflow-hidden rounded-xl bg-surface-channel ring-1 ring-tint/[0.07] hover:ring-accent-primary/40 transition-all duration-200 flex flex-col justify-between",
            GamePicture {
                address: cover,
                class: "absolute inset-0 w-full h-full object-cover opacity-35 scale-105 pointer-events-none select-none",
                GamePicture {
                    address: icon.clone(),
                    class: "absolute inset-0 w-full h-full object-cover opacity-20 blur-sm scale-110 pointer-events-none select-none",
                }
            }
            div { class: "absolute inset-0 bg-gradient-to-t from-surface-base/95 via-surface-base/70 to-surface-base/35 pointer-events-none" }
            div { class: "relative z-10 flex items-center justify-between gap-2 px-3 pt-2.5",
                span { class: "glass-pill inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-primary",
                    span { class: "w-1.5 h-1.5 rounded-full {dot}" }
                    {texts.get(phase_name(room.phase))}
                }
                span { class: "glass-pill inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-secondary",
                    Icon { shape: PEOPLE, size: 12 }
                    {players}
                }
            }
            div { class: "relative z-10 px-3 pb-3 pt-2 flex flex-col gap-2.5",
                div { class: "flex items-center gap-2.5 min-w-0",
                    div { class: "w-9 h-9 rounded-lg glass flex items-center justify-center shrink-0 overflow-hidden",
                        GamePicture { address: icon, class: "w-full h-full object-cover", Gamepad {} }
                    }
                    div { class: "min-w-0 flex-1",
                        p { class: "text-sm font-semibold text-txt-primary truncate leading-tight", {name} }
                        if let Some(host) = room.host_name {
                            p { class: "text-[11px] text-txt-secondary truncate mt-0.5",
                                {texts.fill("voice:games.hostLabel", &[("name", &host)])}
                            }
                        }
                    }
                }
                if is_joined {
                    div { class: "flex items-center gap-1.5",
                        button {
                            r#type: "button",
                            class: "flex-1 {MAIN}",
                            onclick: move |event| {
                                event.stop_propagation();
                                onreturn.call(());
                            },
                            {texts.get("voice:games.returnToGame")}
                        }
                        button {
                            r#type: "button",
                            class: "min-h-8 px-2.5 py-1.5 rounded-lg glass hover:bg-accent-rose/20 text-txt-secondary hover:text-txt-danger text-xs font-medium transition-colors touch:min-h-10",
                            "aria-label": texts.get("voice:games.leaveRoom"),
                            onclick: move |event| {
                                event.stop_propagation();
                                onleave.call(());
                            },
                            {texts.get("voice:games.leaveShort")}
                        }
                    }
                } else {
                    button {
                        r#type: "button",
                        class: "w-full {MAIN}",
                        onclick: move |event| {
                            event.stop_propagation();
                            onjoin.call(());
                        },
                        {texts.get("voice:games.joinRoom")}
                    }
                }
            }
        }
    }
}
