//! Where the tiles of a call are.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_call::{Receive, session::Session};
use veyvox_client::time::sleep;

use super::{
    super::{
        Layout, Participant, participants,
        tiles::{RoomKey, Slot, SlotKey, Tile, TileKey, Zone, find, raster, tiles},
        use_call, use_look, use_phone,
    },
    Lead, SQUARES, Showing,
    bar::{FILL, FILL_NO_MORE},
    chrome::Chrome,
    game::Game,
    person::PersonTile,
    stream::StreamTile,
    strip::{Strip, StripView, ZoneView, thumbnail},
};
use crate::{
    account::Known,
    games::{GameStage, use_arcade},
    host::now_ms,
    layers::{Over, Sorted, Sorting, use_row, use_sorting},
    parts::Icon,
    texts::use_texts,
};

const SPEAKER: &str = "M11 5L6 9H2V15H6L11 19V5ZM15.54 8.46C16.48 9.4 17 10.67 17 12S16.48 14.6 15.54 15.54L14.12 14.12C14.69 13.55 15 12.79 15 12S14.69 10.45 14.12 9.88L15.54 8.46Z";
/// A second click within this makes a double click.
const DOUBLE: i64 = 500;
/// How long a click on a large share waits for a second one before the grid comes back.
const PATIENCE: Duration = Duration::from_millis(300);

/// Something that a tile is dropped on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Spot {
    Tile(SlotKey),
    Zone(Zone),
}

pub(super) type Moving = Sorting<Spot, Spot>;

/// Everybody in the call, as this client shows them.
pub(crate) fn use_people() -> Memo<Vec<Participant>> {
    let phone = use_phone();
    let known: Known = use_context();
    use_memo(move || {
        let known = known.read();
        known
            .as_ref()
            .map_or_default(|world| participants(&phone.session().read(), world))
    })
}

/// The clicks on tiles, of which two at once mean something else than one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Clicks {
    last: Option<(SlotKey, i64)>,
    /// A button began it. It is not there any more for the second click, which does nothing.
    is_from_button: bool,
}

impl Clicks {
    /// Whether this one makes a double click.
    fn is_double(&mut self, key: SlotKey, now: i64) -> bool {
        let is_second = matches!(self.last, Some((last, at)) if last == key && now - at < DOUBLE);
        let is_double = is_second && !self.is_from_button;
        *self = Self {
            last: (!is_second).then_some((key, now)),
            is_from_button: false,
        };
        is_double
    }

    fn press_button(&mut self, key: SlotKey, now: i64) {
        *self = Self {
            last: Some((key, now)),
            is_from_button: true,
        };
    }
}

/// The strip was hidden or shown for one tile and one place of the controls. Another one
/// begins anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Hidden {
    focus: Option<SlotKey>,
    is_over: bool,
    is_set: bool,
}

#[component]
pub(super) fn Grid() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let look = use_look();
    let chrome = use_context::<Chrome>();
    let arcade = use_arcade();
    let people = use_people();
    let (mut focus, mut arrangement) = (look.focus, look.arrangement);
    let mut clicks = use_signal(Clicks::default);
    let mut hidden = use_signal(Hidden::default);

    let received = use_call(move |session: &Session| {
        let has_no_pictures = session.settings().receive == Receive::Audio;
        let people = people.read();
        let ids = people.iter().map(|it| it.id);
        let closed: Vec<_> = ids.filter(|id| session.is_camera_closed(*id)).collect();
        (has_no_pictures, closed)
    });
    let received = use_memo(use_reactive!(|received| received));
    let is_filmed = move |person: &Participant| {
        let received = received.read();
        person.has_camera && (person.is_own || !received.0 && !received.1.contains(&person.id))
    };
    let shown = use_memo(move || {
        let choices = phone.choices();
        let choices = choices.read();
        let mut tiles = tiles(&people.read(), choices.own_view);
        if choices.only_pictures {
            tiles.retain(|tile| tile.is_screen || is_filmed(&tile.person));
        }
        let mut slots: Vec<Slot> = tiles.into_iter().map(Slot::Tile).collect();
        let rooms = arcade.rooms();
        let rooms = rooms.read();
        slots.extend(
            rooms
                .iter()
                .map(|room| Slot::Game(RoomKey::of(&room.game_id, &room.room_id))),
        );
        // The list can come later than the room that was just opened.
        let played = arcade.large_room().map(Slot::Game);
        if let Some(played) = played.filter(|played| !slots.contains(played)) {
            slots.push(played);
        }
        arrangement.read().sort(&mut slots);
        slots
    });
    let layout = use_memo(move || phone.choices().read().layout);

    // Another tile can stand for somebody now, and one can be gone.
    use_effect(move || {
        let tiles = people_of(&shown.read());
        let Some(key) = focus() else {
            return;
        };
        let next = find(&tiles, key).map(Tile::key);
        if next != Some(key) {
            focus.set(next);
        }
    });

    let moving = use_sorting(
        |Over { held, row, .. }: Over<Spot>| (held != row).then_some(row),
        move |(held, target)| {
            let Spot::Tile(held) = held else {
                return;
            };
            let tiles = shown.peek().clone();
            let is_focused = focus.peek().is_some() || arcade.large_room().is_some();
            let has_stage = *layout.peek() != Layout::Grid && !is_focused;
            match target {
                Spot::Tile(target) => {
                    arrangement.write().swap(&tiles, held, target, has_stage);
                    // Whoever takes the place of the large one is large.
                    let now = *focus.peek();
                    let now = now.map(SlotKey::Tile);
                    let next = match now {
                        Some(now) if now == held => target,
                        Some(now) if now == target => held,
                        _ => return,
                    };
                    if let SlotKey::Tile(next) = next {
                        focus.set(Some(next));
                    }
                }
                Spot::Zone(zone) => arrangement.write().put(&tiles, held, zone),
            }
        },
    );

    let watched = use_watched(shown);
    let onmove = use_callback(move |(key, zone)| {
        arrangement.write().put(&shown.peek(), key, zone);
    });

    let is_covered = use_memo(move || arcade.fills_screen())();
    let tiles = shown();
    if tiles.is_empty() {
        return rsx! {
            Nobody { is_filtered: phone.choices().read().only_pictures }
        };
    }

    let is_full = (look.is_full)();
    let layout = layout();
    let is_beside = layout.is_beside();
    let played = arcade.large_room();
    let focused = match (played, focus()) {
        (Some(played), _) => Some(Slot::Game(played)),
        (None, Some(key)) => find(&people_of(&tiles), key).copied().map(Slot::Tile),
        (None, None) => None,
    };
    let staged =
        (layout != Layout::Grid && focused.is_none()).then(|| arrangement.read().staged(&tiles));
    let is_picture = |slot: Slot| {
        slot.tile()
            .is_some_and(|tile| tile.is_screen || is_filmed(&tile.person))
    };
    let is_edge_to_edge = is_full && focused.is_some_and(is_picture);
    let is_over = is_edge_to_edge || is_full && focused.is_none() && layout != Layout::Grid;
    let focus_key = focused.map(|tile| tile.key());
    let is_hidden = {
        let hidden = hidden();
        if hidden.focus == focus_key && hidden.is_over == is_over {
            hidden.is_set
        } else {
            is_over
        }
    };
    let onhide = move |is_hidden| {
        hidden.set(Hidden {
            focus: focus_key,
            is_over,
            is_set: is_hidden,
        });
    };
    let can_fill = move |tile: &Tile| {
        tile.is_screen
            && !tile.person.is_own
            && watched.read().contains(&tile.key())
            && phone.picture_size(tile.view()).is_some()
    };
    let is_stage = staged.is_some();
    // The only large one: nothing is gained by looking at it, or by taking it away.
    let is_sole = |key: SlotKey| staged.as_deref() == Some(&[key]);
    let lead = |key: SlotKey| {
        let zone = if staged.as_ref()?.contains(&key) {
            Zone::Strip
        } else {
            Zone::Stage
        };
        if is_sole(key) {
            return None;
        }
        Some(Lead { key, zone, onmove })
    };
    let cell = |slot: Slot, class: &'static str, has_button: bool| {
        let key = slot.key();
        let can_fill = slot.tile().is_some_and(can_fill) && has_button;
        let is_sole = is_sole(key);
        let showing = Showing {
            can_fill,
            is_still: played.is_some(),
            keeps_place: is_stage,
            ..Showing::default()
        };
        rsx! {
            Cell {
                key: "{key:?}",
                slot,
                showing,
                moving,
                lead: lead(key),
                class,
                onclick: move |()| {
                    // Nobody begins to play by accident: a game has buttons for that.
                    let SlotKey::Tile(tile) = key else {
                        return;
                    };
                    arcade.set_large(false);
                    if clicks.write().is_double(key, now_ms()) && can_fill {
                        look.fill_with(tile);
                    } else if !is_sole {
                        focus.set(Some(tile));
                    }
                },
                onfill: move |()| {
                    if let SlotKey::Tile(tile) = key {
                        arcade.set_large(false);
                        clicks.write().press_button(key, now_ms());
                        look.fill_with(tile);
                    }
                },
            }
        }
    };
    let strip = |tiles: Vec<Slot>, is_zone: bool| {
        let cells = tiles
            .into_iter()
            .map(|tile| cell(tile, thumbnail(is_beside), false));
        rsx! {
            StripView {
                strip: Strip {
                    is_beside,
                    is_hidden,
                    is_over,
                    is_zone,
                },
                moving,
                onhide,
                {cells}
            }
        }
    };

    let content = if let Some(Slot::Game(played)) = focused {
        let mut others = tiles;
        others.retain(|it| *it != Slot::Game(played));
        rsx! {
            div {
                class: "flex-1 min-h-0 min-w-0 flex overflow-hidden relative {direction(is_beside)}",
                div { class: "flex-1 min-h-0 min-w-0 relative p-2 flex flex-col", GameStage {} }
                // Behind a game that fills the screen nothing is drawn.
                if !others.is_empty() && !is_covered {
                    {strip(others, false)}
                }
            }
        }
    } else if let Some(Slot::Tile(tile)) = focused {
        let mut others = tiles;
        others.retain(|it| *it != Slot::Tile(tile));
        let keeps_bar_free = is_edge_to_edge && !is_hidden && !is_beside && !others.is_empty();
        let key = tile.key();
        let slot = SlotKey::Tile(key);
        let can_fill = can_fill(&tile);
        let showing = Showing {
            is_large: true,
            can_fill,
            floats: is_edge_to_edge.then(|| chrome.class()),
            is_faded: is_edge_to_edge && !chrome.is_shown(),
            keeps_place: is_edge_to_edge,
            ..Showing::default()
        };
        let back = if layout == Layout::Grid {
            Back::Grid
        } else {
            Back::Stage
        };
        rsx! {
            div {
                class: "flex-1 min-h-0 min-w-0 flex overflow-hidden relative {direction(is_beside)}",
                class: if is_edge_to_edge { "bg-black" },
                class: if keeps_bar_free { "pb-24" },
                for tile in [tile] {
                    Large {
                        key: "{key:?}",
                        tile,
                        showing,
                        moving,
                        back,
                        onclick: move |()| {
                            if !can_fill {
                                focus.set(None);
                            } else if clicks.write().is_double(slot, now_ms()) {
                                look.fill_with(key);
                            } else {
                                // It can be the first half of a double click.
                                spawn(async move {
                                    sleep(PATIENCE).await;
                                    let is_one = matches!(clicks.peek().last, Some((last, _)) if last == slot);
                                    if is_one && !clicks.peek().is_from_button && *focus.peek() == Some(key) {
                                        focus.set(None);
                                    }
                                });
                            }
                        },
                        onfill: move |()| {
                            clicks.write().press_button(slot, now_ms());
                            look.fill_with(key);
                        },
                        onback: move |()| focus.set(None),
                    }
                }
                if !others.is_empty() {
                    {strip(others, false)}
                }
            }
        }
    } else if let Some(staged) = &staged {
        let (large, small): (Vec<_>, Vec<_>) = tiles
            .into_iter()
            .partition(|tile| staged.contains(&tile.key()));
        let keeps_bar_free = is_full && !is_hidden && !is_beside && !small.is_empty();
        rsx! {
            div {
                class: "flex-1 min-w-0 min-h-0 flex overflow-hidden relative {direction(is_beside)}",
                class: if keeps_bar_free { "pb-24" },
                ZoneView {
                    moving,
                    zone: Zone::Stage,
                    class: "flex-1 min-w-0 min-h-0 flex rounded-xl",
                    if large.is_empty() {
                        p { class: "m-auto px-4 text-center text-sm text-txt-tertiary",
                            {texts.get("voice:layout.emptyStage")}
                        }
                    } else {
                        Cells { count: large.len(),
                            {large.into_iter().map(|tile| cell(tile, CELL, true))}
                        }
                    }
                }
                if !small.is_empty() {
                    {strip(small, true)}
                }
            }
        }
    } else {
        rsx! {
            Cells { count: tiles.len(),
                {tiles.into_iter().map(|tile| cell(tile, CELL, true))}
            }
        }
    };
    rsx! {
        div {
            class: "flex-1 min-w-0 min-h-0 flex",
            onmousemove: move |event| moving.follow(&event),
            {content}
        }
        Sorted { sorting: moving }
    }
}

/// The size comes from what is around it.
const CELL: &str = "w-[var(--cell-w)] h-[var(--cell-h)] flex-shrink-0";

/// Where the strip is, seen from what is large.
const fn direction(is_beside: bool) -> &'static str {
    if is_beside { "flex-row" } else { "flex-col" }
}

/// The tiles without the games.
fn people_of(slots: &[Slot]) -> Vec<Tile> {
    slots.iter().filter_map(Slot::tile).copied().collect()
}

/// The shared screens that are watched here.
fn use_watched(tiles: Memo<Vec<Slot>>) -> Memo<Vec<TileKey>> {
    let phone = use_phone();
    use_memo(move || {
        let session = phone.session();
        let session = session.read();
        let tiles = tiles.read();
        let screens = tiles.iter().filter_map(Slot::tile);
        let screens = screens.filter(|tile| tile.is_screen).map(Tile::key);
        screens.filter(|key| session.watches(key.user)).collect()
    })
}

/// Tiles of one size, as large as there is room for. A last row that is not full is in the
/// middle.
#[component]
fn Cells(count: usize, children: Element) -> Element {
    let mut room = use_signal(|| (0.0, 0.0));
    let raster = use_memo(use_reactive!(|count| {
        let (width, height) = room();
        raster(count, width, height)
    }))();
    #[expect(clippy::cast_precision_loss, reason = "nobody has so many tiles")]
    let columns = raster.columns.max(1) as f64;
    let width = raster.width * columns + 8.0 * (columns - 1.0);
    rsx! {
        div {
            class: "flex-1 overflow-hidden min-h-0 min-w-0",
            onresize: move |event| {
                if let Ok(size) = event.get_border_box_size() {
                    let next = (size.width, size.height);
                    if *room.peek() != next {
                        room.set(next);
                    }
                }
            },
            // Nothing is known of the room before it was drawn once.
            if raster.columns > 0 {
                div {
                    class: "flex flex-wrap content-center justify-center gap-[8px] h-full mx-auto",
                    style: "--cell-w:{raster.width}px;--cell-h:{raster.height}px;width:{width}px",
                    {children}
                }
            }
        }
    }
}

/// A tile that can be dragged and clicked.
#[component]
fn Cell(
    slot: Slot,
    showing: Showing,
    moving: Moving,
    #[props(!optional)] lead: Option<Lead>,
    class: &'static str,
    onclick: Callback<()>,
    onfill: Callback<()>,
) -> Element {
    let texts = use_texts();
    let spot = Spot::Tile(slot.key());
    let row = use_row(moving, spot);
    let drag = drag_class(moving, spot, "hover:opacity-90");
    rsx! {
        div {
            class: "{class} relative group/tile cursor-pointer transition-opacity {drag}",
            onmounted: move |event| row.call(event),
            onmousedown: move |event| moving.press(spot, &event),
            onclick: move |_| onclick.call(()),
            match slot {
                Slot::Tile(tile) => rsx! {
                    Shown { tile, showing, lead }
                },
                Slot::Game(room) => rsx! {
                    Game { room }
                },
            }
            if showing.can_fill {
                button {
                    r#type: "button",
                    class: "absolute top-2 right-2 z-10 h-6 w-6 bg-black/60 hover:bg-black/80 rounded-md flex items-center justify-center text-white/80 hover:text-white transition-opacity duration-200 opacity-0 group-hover/tile:opacity-100 focus-visible:opacity-100 touch-hit",
                    title: texts.get("voice:controls.fullscreen"),
                    onclick: move |event| {
                        event.stop_propagation();
                        onfill.call(());
                    },
                    Icon { shape: FILL, size: 14 }
                }
            }
        }
    }
}

fn drag_class(moving: Moving, spot: Spot, usual: &'static str) -> String {
    let held = if moving.is_held(spot) {
        "opacity-40"
    } else {
        usual
    };
    // The ring is outside of the tile, clear of the one of who speaks.
    let target = if moving.target() == Some(spot) {
        "ring-4 ring-accent-primary ring-offset-[3px] ring-offset-surface-base rounded-xl"
    } else {
        ""
    };
    format!("{held} {target}")
}

#[component]
fn Shown(tile: Tile, showing: Showing, #[props(!optional)] lead: Option<Lead>) -> Element {
    if tile.is_screen {
        rsx! {
            StreamTile { tile, showing, lead }
        }
    } else {
        rsx! {
            PersonTile { tile, showing, lead }
        }
    }
}

/// Where a large tile goes back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Back {
    Grid,
    Stage,
}

/// The one tile that is looked at.
#[component]
fn Large(
    tile: Tile,
    showing: Showing,
    moving: Moving,
    back: Back,
    onclick: Callback<()>,
    onfill: Callback<()>,
    onback: Callback<()>,
) -> Element {
    let texts = use_texts();
    let chrome = use_context::<Chrome>();
    let is_full = (use_look().is_full)();
    let spot = Spot::Tile(SlotKey::Tile(tile.key()));
    let row = use_row(moving, spot);
    let drag = drag_class(moving, spot, "");
    let (hint, title, label) = match back {
        Back::Grid => (
            "voice:grid.returnToGridHint",
            "voice:grid.backToGrid",
            "voice:grid.gridButton",
        ),
        Back::Stage => (
            "voice:layout.returnToStageHint",
            "voice:layout.backToStage",
            "voice:layout.stage",
        ),
    };
    let floats = showing.floats.is_some();
    let place = showing.floats.map_or_else(
        || "top-4".to_owned(),
        |class| format!("top-[3.5rem] pointer-events-none transition-opacity {class}"),
    );
    let button = match (floats, showing.is_faded) {
        (false, _) => "bg-black/60 hover:bg-black/80",
        (true, false) => "glass-bubble pointer-events-auto",
        (true, true) => "glass-bubble pointer-events-none",
    };
    let button = format!(
        "h-7 rounded-lg flex items-center text-white/70 hover:text-white transition-colors {button}"
    );
    rsx! {
        div {
            class: "flex-1 min-h-0 min-w-0 relative cursor-pointer {drag}",
            class: if !floats { "p-2" },
            title: if floats { None } else { Some(texts.get(hint)) },
            onmounted: move |event| row.call(event),
            onmousedown: move |event| moving.press(spot, &event),
            onclick: move |_| onclick.call(()),
            Shown { tile, showing, lead: None }
            div {
                class: "absolute right-4 z-10 flex items-center gap-2 {place}",
                onmousemove: move |_| {
                    if floats {
                        chrome.hold();
                    }
                },
                if showing.can_fill {
                    button {
                        r#type: "button",
                        class: "w-7 justify-center {button}",
                        title: texts
                            .get(
                                if is_full { "voice:controls.exitFullscreen" } else { "voice:controls.fullscreen" },
                            ),
                        onclick: move |event| {
                            event.stop_propagation();
                            onfill.call(());
                        },
                        Icon { shape: if is_full { FILL_NO_MORE } else { FILL }, size: 16 }
                    }
                }
                button {
                    r#type: "button",
                    class: "px-3 gap-2 {button}",
                    title: texts.get(title),
                    onclick: move |event| {
                        event.stop_propagation();
                        onback.call(());
                    },
                    Icon { shape: SQUARES, size: 16 }
                    span { class: "text-xs font-medium", {texts.get(label)} }
                }
            }
        }
    }
}

/// Nothing to look at.
#[component]
fn Nobody(is_filtered: bool) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    rsx! {
        div { class: "flex-1 flex items-center justify-center",
            div { class: "text-center flex flex-col items-center",
                Icon { shape: SPEAKER, size: 48, class: "text-txt-tertiary/40 mb-3" }
                p { class: "text-txt-tertiary text-sm",
                    {
                        texts
                            .get(
                                if is_filtered { "voice:grid.noVideoParticipants" } else { "voice:grid.waitingForOthers" },
                            )
                    }
                }
                if is_filtered {
                    button {
                        r#type: "button",
                        class: "mt-3 rounded-lg px-3 py-2 text-sm font-medium bg-accent-primary/20 text-txt-primary hover:bg-accent-primary/30 touch:min-h-10",
                        onclick: move |_| phone.choose(|it| it.only_pictures = false),
                        {texts.get("voice:grid.showAllParticipants")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use veyvox_domain::ids::UserId;

    use super::*;

    const ONE: SlotKey = SlotKey::Tile(TileKey {
        user: UserId::new(1),
        is_screen: true,
    });
    const OTHER: SlotKey = SlotKey::Tile(TileKey {
        user: UserId::new(2),
        is_screen: true,
    });

    #[test]
    fn two_clicks_at_once_on_one_tile_are_a_double_click() {
        let mut clicks = Clicks::default();

        assert!(!clicks.is_double(ONE, 0));
        assert!(clicks.is_double(ONE, 200));
        // A third one begins anew.
        assert!(!clicks.is_double(ONE, 300));
    }

    #[test]
    fn slow_clicks_and_other_tiles_make_none() {
        let mut clicks = Clicks::default();

        assert!(!clicks.is_double(ONE, 0));
        assert!(!clicks.is_double(ONE, DOUBLE));
        assert!(!clicks.is_double(OTHER, DOUBLE + 1));
    }

    #[test]
    fn the_second_click_on_a_button_that_went_away_does_nothing() {
        let mut clicks = Clicks::default();

        clicks.press_button(ONE, 0);

        assert!(!clicks.is_double(ONE, 100));
    }
}
