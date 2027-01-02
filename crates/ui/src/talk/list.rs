//! The messages of a conversation, and which of them are on the screen.
//!
//! Where the list stands is kept by the engine, which holds it still while messages come
//! and go: `data-scroll-anchor`, `data-scroll-row` and `data-scroll-here`. See
//! `docs/systems/message-list.md` for the rules.

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    time::Duration,
};

use dioxus::{core::Task, prelude::*};
use veyvox_client::time::sleep;
use veyvox_client::world::{
    World,
    history::{History, Loading, Window},
};
use veyvox_domain::ids::{ConversationId, MessageId};
use veyvox_locale::DateStyle;
use veyvox_protocol::MessageKind;

use super::{
    Jump,
    lines::{Line, Whispers, first_unread, lines, reaches},
    poke::use_shaking,
    positions::{Positions, first_seen},
    row::{OutgoingRow, Row},
    system::System,
    use_talk,
    welcome::Welcome,
    whisper::WhisperRow,
};
use crate::{
    account::Known,
    desk::Desk,
    host::use_host,
    measure,
    parts::{Icon, use_toasts},
    texts::{Texts, use_texts},
};

/// The room above the messages for those that are still to come.
const OLDER_SLOT: f64 = 200.0;
/// The next part is asked for this close to either end.
const NEAR_EDGE: f64 = OLDER_SLOT + 50.0;
/// Whoever is this close to the end sees the newest message.
const AT_END: f64 = 150.0;
/// Whoever is further away than this is offered a way back.
const FAR: f64 = 5000.0;
/// What is left free above the first new message.
const ABOVE_UNREAD: i32 = 64;

/// Something was read that was on the screen for this long.
const READ_AFTER: Duration = Duration::from_millis(200);
/// Whoever stopped scrolling for this long is reading.
const SETTLED: Duration = Duration::from_millis(100);
const FLASH: Duration = Duration::from_secs(2);
/// An answer that takes no longer is not announced.
const LOADING_AFTER: Duration = Duration::from_millis(200);
const LOADING_OLDER_AFTER: Duration = Duration::from_millis(50);

const DOWN: &str = "M7.41 8.59L12 13.17l4.59-4.58L18 10l-6 6-6-6z";

/// What the list shows.
#[derive(Debug, Clone, PartialEq)]
struct View {
    lines: Vec<Line>,
    has_older: bool,
    is_present: bool,
    loading: Loading,
    is_loading_older: bool,
    /// The first message, if there are older ones to ask for.
    older: Option<MessageId>,
    /// The last one, if there are newer ones to ask for.
    newer: Option<MessageId>,
    newest: Option<MessageId>,
}

impl View {
    fn of(world: &World, place: ConversationId, unread: Option<MessageId>, texts: Texts) -> Self {
        let is_same_day = |one, other| texts.is_same_day(one, other);
        let me = world.me().id;
        let whispers = |is_present| Whispers {
            replies: world.whispers(place),
            is_present,
        };
        let Some(history) = world.history(place) else {
            return Self {
                lines: lines(
                    &[],
                    world.outgoing(place),
                    whispers(false),
                    me,
                    None,
                    is_same_day,
                ),
                has_older: false,
                is_present: false,
                loading: Loading::Asked,
                is_loading_older: false,
                older: None,
                newer: None,
                newest: None,
            };
        };
        let messages = history.messages();
        let first = messages.first().map(|it| it.id);
        let last = messages.last().map(|it| it.id);
        let is_asked = |id: Option<MessageId>, window: fn(MessageId) -> Window| {
            id.is_some_and(|id| history.is_asked(window(id)))
        };
        let is_loading_older = is_asked(first, Window::Before);
        let is_loading_newer = is_asked(last, Window::After);
        Self {
            lines: lines(
                messages,
                world.outgoing(place),
                whispers(history.is_present()),
                me,
                unread,
                is_same_day,
            ),
            has_older: history.has_older(),
            is_present: history.is_present(),
            loading: history.loading(),
            is_loading_older,
            older: first.filter(|_| history.has_older() && !is_loading_older),
            newer: last.filter(|_| !history.is_present() && !is_loading_newer),
            newest: last,
        }
    }

    /// The messages that are there, oldest first.
    fn messages(&self) -> Vec<MessageId> {
        let messages = self.lines.iter().filter_map(|line| match line {
            Line::Message { message, .. } => Some(message.id),
            _ => None,
        });
        messages.collect()
    }

    fn has(&self, id: MessageId) -> bool {
        self.lines
            .iter()
            .any(|line| matches!(line, Line::Message { message, .. } if message.id == id))
    }

    fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Where the list was told to go. Each time with another number, so that it can be told
/// twice to go to the same place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    turn: u64,
    to: Aim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aim {
    Nowhere,
    /// Below what is left free. With less than nothing its beginning is above the list.
    Below(MessageId, i32),
    Middle(MessageId),
    End,
}

impl Target {
    /// What the engine is told about a message.
    fn here(self, id: MessageId) -> Option<String> {
        let turn = self.turn;
        match self.to {
            Aim::Below(it, free) if it == id => Some(format!("{turn} {free}")),
            Aim::Middle(it) if it == id => Some(format!("{turn} center")),
            _ => None,
        }
    }

    fn end(self) -> Option<String> {
        (self.to == Aim::End).then(|| format!("{} 0", self.turn))
    }
}

/// What the list does by itself.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Lister {
    desk: Desk,
    place: ConversationId,
    target: Signal<Target>,
    /// Go to the newest message when it is there.
    returns: Signal<bool>,
    is_at_end: Signal<bool>,
    is_far: Signal<bool>,
    /// The messages that are drawn.
    rows: Signal<BTreeMap<MessageId, Rc<MountedData>>>,
    frame: Signal<Option<Rc<MountedData>>>,
    settling: Signal<Option<Task>>,
}

impl Lister {
    pub(super) fn new(desk: Desk, place: ConversationId) -> Self {
        let to = Aim::Nowhere;
        Self {
            desk,
            place,
            target: Signal::new(Target { turn: 0, to }),
            returns: Signal::new(false),
            is_at_end: Signal::new(true),
            is_far: Signal::new(false),
            rows: Signal::new(BTreeMap::new()),
            frame: Signal::new(None),
            settling: Signal::new(None),
        }
    }

    fn go(mut self, to: Aim) {
        let turn = self.target.peek().turn + 1;
        self.target.set(Target { turn, to });
    }

    fn look(self, window: Window) {
        self.desk.change(|world| world.look(self.place, window));
    }

    /// Says that this is the open conversation now, where nothing has to be asked for.
    fn come(self) {
        self.desk.change(|world| {
            world.come_to(self.place);
            Vec::new()
        });
    }

    /// Remembers where the list stands, once it does not move any more.
    fn settle(mut self, view: Memo<Option<View>>, positions: Positions) {
        if let Some(task) = self.settling.take() {
            task.cancel();
        }
        self.settling.set(Some(spawn(async move {
            sleep(SETTLED).await;
            let (messages, is_at_end) = {
                let view = view.peek();
                let Some(view) = view.as_ref().filter(|view| !view.is_empty()) else {
                    return;
                };
                (view.messages(), view.is_present && *self.is_at_end.peek())
            };
            if is_at_end {
                positions.set(self.place, None);
                return;
            }
            let there: BTreeSet<_> = messages.iter().copied().collect();
            self.rows.write().retain(|id, _| there.contains(id));
            let Some(frame) = self.frame.peek().clone() else {
                return;
            };
            let Ok(frame) = measure::around(&frame).await else {
                return;
            };
            let first = first_seen(&messages, |id| {
                let row = self.rows.peek().get(&id).cloned();
                async move {
                    let around = measure::around(&*row?).await.ok()?;
                    Some((
                        around.min_y() - frame.min_y(),
                        around.max_y() - frame.min_y(),
                    ))
                }
            });
            if let Some(first) = first.await {
                positions.set(self.place, Some(first));
            }
        })));
    }

    /// Goes to the newest message, wherever the list is.
    pub(super) fn return_to_present(mut self) {
        let known = self.desk.known.peek();
        let history = known.as_ref().and_then(|world| world.history(self.place));
        let is_present = history.is_some_and(veyvox_client::world::history::History::is_present);
        drop(known);
        if is_present {
            self.go(Aim::End);
        } else {
            self.returns.set(true);
            self.look(Window::Newest);
        }
    }
}

/// The messages of the conversation that is open.
#[component]
pub(super) fn List() -> Element {
    let texts = use_texts();
    let talk = use_talk();
    let lister: Lister = use_context();
    let known: Known = use_context();
    let positions: Positions = use_context();
    let mut frame = lister.frame;
    let host = use_host();
    let mut held = use_hook(|| CopyValue::new(None));
    let unread = use_signal(|| None::<MessageId>);
    let view = use_memo(move || {
        let known = known.read();
        known
            .as_ref()
            .map(|world| View::of(world, talk.place, unread(), texts))
    });
    let flash = use_signal(|| None::<MessageId>);
    use_arrival(&lister, view, unread, &positions);
    use_return(talk.place, unread);
    use_jumps(lister, view, flash);
    let shaking = use_shaking(talk.place, move |look| {
        view.peek().as_ref().and_then(|view| look(&view.lines))
    });
    use_reading(&lister, view);

    if !talk.rights.read().can_read {
        return rsx! {
            div { class: "flex-1 flex items-center justify-center text-txt-tertiary text-[14px] px-6 text-center",
                {texts.get("chat:list.noHistoryPermission")}
            }
        };
    }
    let shown = view.read();
    let Some(shown) = shown.as_ref() else {
        return rsx! {
            div { class: "flex-1" }
        };
    };
    let is_away = !shown.is_empty() && ((lister.is_far)() || !shown.is_present);
    rsx! {
        div { class: "flex-1 relative min-h-0",
            div {
                class: "h-full overflow-y-auto overflow-x-hidden no-scrollbar",
                "data-scroll-anchor": if shown.is_present { "end" } else { "row" },
                "data-selects-around": "",
                onmounted: move |event| {
                    held.set(host.hold_list(&event));
                    frame.set(Some(event.data()));
                },
                onscroll: move |event| {
                    scrolled(lister, view, &event);
                    lister.settle(view, positions.clone());
                },
                if shown.has_older {
                    div { style: "height:{OLDER_SLOT}px",
                        if shown.is_loading_older {
                            OlderSkeleton {}
                        }
                    }
                } else if !shown.is_empty() || shown.loading == Loading::Idle {
                    Welcome {}
                }
                div {
                    class: "pt-4",
                    style: "padding-bottom:var(--composer-clearance, 80px)",
                    for line in shown.lines.iter() {
                        Shown {
                            key: "{line.key()}",
                            line: line.clone(),
                            here: match line {
                                Line::Message { message, .. } => (lister.target)().here(message.id),
                                _ => None,
                            },
                            is_flashing: matches!(
                                line,
                                Line::Message { message, .. } if flash() == Some(message.id)
                            ),
                            poke: match line {
                                Line::Message { message, .. } => shaking()
                                    .filter(|it| it.message == message.id)
                                    .map(|it| it.poke),
                                _ => None,
                            },
                        }
                    }
                }
                div { "data-scroll-row": "end", "data-scroll-here": (lister.target)().end() }
            }
            if shown.is_empty() {
                match shown.loading {
                    Loading::Asked => rsx! {
                        Skeleton {}
                    },
                    Loading::Failed => rsx! {
                        NotLoaded { onretry: move |()| lister.look(Window::Newest) }
                    },
                    Loading::Idle => rsx! {},
                }
            }
            if is_away {
                button {
                    r#type: "button",
                    class: "absolute bottom-20 left-1/2 -translate-x-1/2 z-[120] glass-bubble px-4 py-2 flex items-center gap-2 rounded-full text-txt-secondary hover:text-txt-primary transition-all animate-fade-in cursor-pointer touch:min-h-10",
                    onclick: move |_| lister.return_to_present(),
                    Icon { shape: DOWN, size: 18 }
                    span { class: "text-[13px] font-medium", {texts.get("chat:list.jumpToPresent")} }
                }
            }
        }
    }
}

/// Asks for the messages, and goes to where somebody was, or to the first one that is new.
fn use_arrival(
    lister: &Lister,
    view: Memo<Option<View>>,
    mut unread: Signal<Option<MessageId>>,
    positions: &Positions,
) {
    let lister = *lister;
    let known = lister.desk.known;
    let place = lister.place;
    // Up to where it was read before it was opened.
    let read = use_hook(|| {
        let known = known.peek();
        let unread = known.as_ref()?.unread();
        unread.read_until(place).filter(|_| unread.is_unread(place))
    });
    let left = use_hook(|| positions.get(place));
    let jump = use_context::<Jump>().0;
    let mut has_arrived = use_signal(|| false);
    let mut has_looked_back = use_signal(|| false);

    use_effect(move || {
        let is_there = known.peek().as_ref().is_some_and(|world| {
            let history = world.history(place);
            let has_left = |it: &History| left.is_some_and(|(id, _)| it.message(id).is_some());
            history.is_some_and(|it| {
                (it.is_present() || has_left(it)) && it.loading() == Loading::Idle
            })
        });
        if is_there {
            lister.come();
        } else {
            lister.look(Window::Newest);
        }
    });
    use_effect(move || {
        let is_ready = view
            .read()
            .as_ref()
            .is_some_and(|view| !view.is_empty() && view.loading != Loading::Asked);
        if !is_ready || *has_arrived.peek() {
            return;
        }
        if jump.peek().is_some() {
            // Whoever came for a message goes there.
            has_arrived.set(true);
            return;
        }
        if let Some((id, below)) = left {
            if view.peek().as_ref().is_some_and(|view| view.has(id)) {
                has_arrived.set(true);
                return lister.go(Aim::Below(id, below));
            }
            if !*has_looked_back.peek() {
                has_looked_back.set(true);
                return lister.look(Window::Around(id));
            }
        }
        let known = known.peek();
        let Some(world) = known.as_ref() else {
            return;
        };
        if let (Some(read), Some(history)) = (read, world.history(place)) {
            if reaches(history, read) {
                let first = first_unread(history, read, world.me().id);
                if let Some(id) = first {
                    unread.set(first);
                    lister.go(Aim::Below(id, ABOVE_UNREAD));
                }
            } else if !*has_looked_back.peek() {
                drop(known);
                has_looked_back.set(true);
                return lister.look(Window::Around(read));
            }
        }
        has_arrived.set(true);
    });
}

/// Who marks a message as unread sees from where on. Otherwise reading only goes forward, and
/// the line stays.
fn use_return(place: ConversationId, mut unread: Signal<Option<MessageId>>) {
    let known: Known = use_context();
    let read = use_memo(move || known.read().as_ref()?.unread().read_until(place));
    let mut before = use_signal(|| *read.peek());
    use_effect(move || {
        let now = read();
        let went_back = now < *before.peek();
        before.set(now);
        let known = known.peek();
        if let (true, Some(world), Some(now)) = (went_back, known.as_ref(), now) {
            let history = world.history(place);
            unread.set(history.and_then(|it| first_unread(it, now, world.me().id)));
        }
    });
}

/// Goes to a message, which is asked for if it is not there.
fn use_jumps(mut lister: Lister, view: Memo<Option<View>>, mut flash: Signal<Option<MessageId>>) {
    let texts = use_texts();
    let toasts = use_toasts();
    let mut jump = use_context::<Jump>().0;
    let mut has_asked = use_signal(|| false);
    let mut fading = use_signal(|| None::<Task>);

    use_effect(move || {
        let view = view.read();
        let (Some(view), Some(id)) = (view.as_ref(), jump()) else {
            return;
        };
        if view.has(id) {
            lister.go(Aim::Middle(id));
            flash.set(Some(id));
            if let Some(task) = fading.take() {
                task.cancel();
            }
            fading.set(Some(spawn(async move {
                sleep(FLASH).await;
                flash.set(None);
            })));
        } else if !*has_asked.peek() {
            has_asked.set(true);
            return lister.look(Window::Around(id));
        } else {
            match view.loading {
                Loading::Asked => return,
                Loading::Failed => toasts.warn(texts.get("chat:list.jump.failed")),
                Loading::Idle => toasts.warn(texts.get("chat:list.jump.unavailable")),
            }
        }
        has_asked.set(false);
        jump.set(None);
    });
    use_effect(move || {
        let view = view.read();
        let Some(view) = view.as_ref().filter(|_| (lister.returns)()) else {
            return;
        };
        match view.loading {
            Loading::Asked => return,
            Loading::Failed => toasts.warn(texts.get("chat:list.jump.presentFailed")),
            Loading::Idle => lister.go(Aim::End),
        }
        lister.returns.set(false);
    });
}

/// Tells the server what was read.
fn use_reading(lister: &Lister, view: Memo<Option<View>>) {
    let lister = *lister;
    let newest = use_memo(move || {
        let view = view.read();
        let view = view.as_ref().filter(|view| view.is_present)?;
        view.newest.filter(|_| (lister.is_at_end)())
    });
    use_resource(move || {
        let is_seen = newest().is_some();
        async move {
            if !is_seen {
                return;
            }
            sleep(READ_AFTER).await;
            let known = lister.desk.known;
            if known
                .peek()
                .as_ref()
                .is_none_or(|world| world.is_read(lister.place))
            {
                return;
            }
            lister.desk.tell(|world| world.read(lister.place));
        }
    });
}

fn scrolled(mut lister: Lister, view: Memo<Option<View>>, event: &ScrollData) {
    let top = event.scroll_top();
    let to_end = f64::from(event.scroll_height()) - f64::from(event.client_height()) - top;
    for (state, is_so) in [
        (&mut lister.is_at_end, to_end < AT_END),
        (&mut lister.is_far, to_end > FAR),
    ] {
        if *state.peek() != is_so {
            state.set(is_so);
        }
    }
    let view = view.peek();
    let Some(view) = view.as_ref() else {
        return;
    };
    let older = view.older.filter(|_| top < NEAR_EDGE).map(Window::Before);
    let newer = view.newer.filter(|_| to_end < NEAR_EDGE).map(Window::After);
    if let Some(window) = older.or(newer) {
        lister.look(window);
    }
}

/// One thing in the list. `here` tells the engine to go to it.
#[component]
fn Shown(
    line: Line,
    #[props(!optional)] here: Option<String>,
    is_flashing: bool,
    /// The poke for which the picture beside it shakes.
    #[props(!optional)]
    poke: Option<MessageId>,
) -> Element {
    let texts = use_texts();
    let mut rows = use_context::<Lister>().rows;
    let message = match &line {
        Line::Message { message, .. } => Some(message.id),
        _ => None,
    };
    rsx! {
        div {
            "data-scroll-row": "",
            "data-scroll-here": here,
            onmounted: move |event| {
                if let Some(id) = message {
                    rows.write().insert(id, event.data());
                }
            },
            class: if is_flashing { "message-jump-highlight" },
            match line {
                Line::Day(at) => rsx! {
                    div { class: "flex items-center px-5 my-2 select-none pointer-events-none",
                        div { class: "flex-1 h-[1px] bg-border-hard" }
                        span { class: "px-[14px] text-[11px] font-bold text-txt-tertiary leading-tight",
                            {texts.date(at, DateStyle::Full)}
                        }
                        div { class: "flex-1 h-[1px] bg-border-hard" }
                    }
                },
                Line::Unread(day) => rsx! {
                    UnreadDivider { day: day.map(|at| texts.date(at, DateStyle::Full)) }
                },
                Line::Message { message, .. } if message.kind == MessageKind::System => rsx! {
                    System { message }
                },
                Line::Message { message, has_head } => rsx! {
                    Row { message, has_head, poke }
                },
                Line::Outgoing { message, has_head } => rsx! {
                    OutgoingRow { message, has_head }
                },
                Line::Whisper(reply) => rsx! {
                    WhisperRow { reply: *reply }
                },
            }
        }
    }
}

#[component]
fn UnreadDivider(#[props(!optional)] day: Option<String>) -> Element {
    let texts = use_texts();
    let name = match &day {
        Some(day) => texts.fill("chat:list.unread.dividerWithDate", &[("date", day)]),
        None => texts.get("chat:list.unread.divider"),
    };
    rsx! {
        div {
            role: "separator",
            "aria-label": name,
            class: "flex items-center pl-5 pr-4 my-2 select-none pointer-events-none",
            div { class: "flex-1 h-px bg-accent-rose/50" }
            if let Some(day) = day {
                span { class: "px-[14px] text-[11px] font-bold leading-tight text-txt-tertiary", {day} }
                div { class: "flex-1 h-px bg-accent-rose/50" }
            }
            span { class: "ml-2 rounded-full bg-accent-rose/15 px-2 py-[1px] text-[11px] font-bold leading-4 text-accent-rose",
                {texts.get("chat:list.unread.label")}
            }
        }
    }
}

/// Whether something has gone on for so long that it is worth saying.
fn use_patience(patience: Duration) -> bool {
    let mut is_over = use_signal(|| false);
    use_future(move || async move {
        sleep(patience).await;
        is_over.set(true);
    });
    is_over()
}

/// How a message looks that is not there yet. The widths are different in every row.
#[component]
fn Ghost(
    index: u32,
    name_width: u32,
    text_width: u32,
    #[props(default)] more_width: Option<u32>,
) -> Element {
    let delay = format!("animation-delay:{}ms", index * 150);
    rsx! {
        div { class: "skeleton skeleton-circle w-10 h-10 flex-shrink-0", style: "{delay}" }
        div { class: "flex-1 space-y-2 pt-1",
            div { class: "skeleton skeleton-bar", style: "width:{name_width}%;{delay}" }
            div { class: "skeleton skeleton-bar h-2.5", style: "width:{text_width}%;{delay}" }
            if let Some(width) = more_width {
                div { class: "skeleton skeleton-bar h-2.5", style: "width:{width}%;{delay}" }
            }
        }
    }
}

#[component]
fn OlderSkeleton() -> Element {
    let texts = use_texts();
    if !use_patience(LOADING_OLDER_AFTER) {
        return rsx! {};
    }
    rsx! {
        div {
            class: "px-4 pt-4",
            role: "status",
            "aria-label": texts.get("chat:list.loadingOlder"),
            for index in 0..3 {
                div { key: "{index}", class: "flex gap-3", class: if index < 2 { "mb-5" },
                    Ghost {
                        index,
                        name_width: 22 + index * 9 % 18,
                        text_width: 55 + index * 11 % 35,
                    }
                }
            }
        }
    }
}

#[component]
fn Skeleton() -> Element {
    let texts = use_texts();
    if !use_patience(LOADING_AFTER) {
        return rsx! {};
    }
    rsx! {
        div {
            class: "absolute inset-0 z-10 bg-surface-chat flex flex-col justify-end px-4 pb-6 pointer-events-none",
            role: "status",
            "aria-label": texts.get("chat:list.loading"),
            for index in 0..7 {
                div { key: "{index}", class: "flex gap-3 mb-5",
                    Ghost {
                        index,
                        name_width: 20 + index * 7 % 20,
                        text_width: 50 + index * 13 % 40,
                        more_width: (index % 2 == 0).then_some(30 + index * 11 % 35),
                    }
                }
            }
        }
    }
}

#[component]
fn NotLoaded(onretry: Callback<()>) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "absolute inset-0 z-10 flex items-center justify-center bg-surface-chat px-6",
            div {
                role: "alert",
                class: "flex max-w-sm flex-col items-center gap-1 text-center",
                p { class: "text-[15px] font-semibold text-txt-primary", {texts.get("chat:list.loadFailed")} }
                button {
                    r#type: "button",
                    class: "mt-3 rounded-full bg-accent-primary px-4 py-1.5 text-[14px] font-medium text-white transition-colors hover:bg-accent-primary/80 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary/60 focus-visible:ring-offset-2 focus-visible:ring-offset-surface-chat touch:min-h-10",
                    onclick: move |_| onretry.call(()),
                    {texts.get("common:actions.tryAgain")}
                }
            }
        }
    }
}
