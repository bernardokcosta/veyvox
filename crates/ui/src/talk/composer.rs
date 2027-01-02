//! The field to write in.
//!
//! The field itself shows no text, only the caret and what is selected. Right behind it
//! the same text is drawn with the mentions in colour, which also makes the field as high
//! as its text. Both have to break their lines at the same places.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::time::sleep;
use veyvox_client::{
    api::Kind,
    world::{World, outbox::Outgoing},
};
use veyvox_domain::ids::{ConversationId, MessageId};
use veyvox_protocol::{AuthorId, ClientEvent, MAX_MESSAGE_LENGTH, MessageKind, sticker_address};

use super::{
    attach::{Staged, use_attach},
    commands::{Commands, Given, Mirror, Popover, Pressed, use_commands},
    draft::{Shown, typed_name},
    drafts::{Draft, Drafts},
    list::Lister,
    mentions::{Candidate, Candidates, candidates},
    people::{Mentioned, author, mentioned_person, mentioned_role},
    typing::Typing,
    use_part, use_talk,
};
use crate::{
    account::{Known, use_view},
    desk::{Desk, use_desk},
    frame::use_edges_of_frame,
    host::{FRAME, command, now_ms, use_host},
    layers::{Handle, use_layers},
    layout::{Layout, use_layout},
    measure,
    parts::{Icon, Spinner},
    pick::{GifSearch, InputPicker, Picked, Tab},
    texts::{Texts, use_texts},
    transfers::{Transfers, use_transfers},
    viewers::use_viewers,
};

/// From here on it says how many are left.
const COUNT_FROM: usize = MAX_MESSAGE_LENGTH - 200;
/// Others are told this often that somebody writes.
const TYPING_EVERY_MS: i64 = 3000;
/// Between the field and the last message.
const GAP: f64 = 12.0;
/// Below the field, next to columns.
const BELOW: f64 = 12.0;
/// How wide the list of names is.
const LIST_WIDTH: f64 = 280.0;

const ATTACH: &str = "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm5 11h-4v4h-2v-4H7v-2h4V7h2v4h4v2z";
const GIF: &str = "M2 5.5A2.5 2.5 0 0 1 4.5 3h15A2.5 2.5 0 0 1 22 5.5v13a2.5 2.5 0 0 1-2.5 2.5h-15A2.5 2.5 0 0 1 2 18.5v-13ZM5.1 14V10h3.2v1.2H6.5v.6h1.6v1.1H6.5V14H5.1Zm4.5 0V10h1.4v4H9.6Zm2.5 0V10h3.2v1.2h-1.8v.5h1.6v1h-1.6V14h-1.4Z";
const EMOJI: &str = "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8zm3.5-9c.83 0 1.5-.67 1.5-1.5S16.33 8 15.5 8 14 8.67 14 9.5s.67 1.5 1.5 1.5zm-7 0c.83 0 1.5-.67 1.5-1.5S9.33 8 8.5 8 7 8.67 7 9.5s.67 1.5 1.5 1.5zm3.5 6.5c2.33 0 4.31-1.46 5.11-3.5H6.89c.8 2.04 2.78 3.5 5.11 3.5z";
const CLOSE: &str = "M18.4 4L12 10.4L5.6 4L4 5.6L10.4 12L4 18.4L5.6 20L12 13.6L18.4 20L20 18.4L13.6 12L20 5.6L18.4 4Z";
const SEND: &str = "M3.4 20.4l17.45-7.48a1 1 0 000-1.84L3.4 3.6a.993.993 0 00-1.39.91L2 9.12c0 .5.37.93.87.99L17 12 2.87 13.88c-.5.07-.87.5-.87 1l.01 4.61c0 .71.73 1.2 1.39.91z";

/// How the text is set, in the field and behind it.
pub(super) const TEXT: &str = "block w-full py-[10px] px-1 text-[15px] leading-[1.375rem]";

/// A name that is being typed, and who it can be.
#[derive(Debug, Clone, PartialEq)]
struct Picker {
    /// Where the `@` is in the draft.
    at: usize,
    candidates: Vec<Candidate>,
}

/// How far the field is from the lower edge.
pub(super) fn below(layout: Layout, height: f64) -> &'static str {
    if !layout.is_pocket() {
        "12px"
    } else if layout.covered(height) > 0.0 {
        "0px"
    } else if layout.is_writing() {
        "4px"
    } else {
        "(var(--safe-bottom) + 6px)"
    }
}

/// The field, over the end of the messages. Says in `clearance` how much room they need, not
/// counting what is [below] it, and in `typing` how much more while others write.
#[component]
pub(super) fn Composer(
    placeholder: String,
    clearance: Signal<f64>,
    typing: Signal<f64>,
) -> Element {
    let texts = use_texts();
    let talk = use_talk();
    let (layout, layers) = (use_layout(), use_layers());
    let below = below(layout, layers.size().height);
    let mut clearance = clearance;
    let can_send = talk.rights.read().can_send;
    // The one of another conversation can be there before this one is gone.
    let mut edges = use_edges_of_frame();
    let mut own_floor = use_signal(|| 0.0_f64);
    let mut whole = use_signal(|| None::<Handle>);
    use_drop(move || {
        let floor = edges.peek().floor;
        if (floor - *own_floor.peek()).abs() < f64::EPSILON {
            edges.write().floor = 0.0;
        }
    });
    rsx! {
        div {
            class: "absolute left-2 right-2 desktop:left-3 desktop:right-3 z-[110] glass-bubble rounded-[14px]",
            style: "bottom:calc({below})",
            onmounted: move |event| whole.set(Some(Handle(event.data()))),
            onresize: move |event| {
                if let Ok(size) = event.get_border_box_size() {
                    let needed = (size.height + GAP).ceil();
                    if (*clearance.peek() - needed).abs() >= 1.0 {
                        clearance.set(needed);
                        let floor = needed + BELOW;
                        own_floor.set(floor);
                        edges.write().floor = floor;
                    }
                }
            },
            if can_send {
                Typing { room: typing }
                Reply {}
                Writer { placeholder, whole }
            } else {
                div { class: "flex items-center justify-center py-[14px] px-4",
                    span { class: "text-txt-tertiary text-[14px]", {texts.get("chat:composer.noPermission")} }
                }
            }
        }
    }
}

/// The message that is being answered.
#[component]
fn Reply() -> Element {
    let texts = use_texts();
    let talk = use_talk();
    let drafts: Drafts = use_context();
    let name = use_part(move |world, place| {
        let answered = drafts.read(place).reply_to?;
        Some(author(world, &answered).name)
    });
    let Some(name) = name.flatten() else {
        return rsx! {};
    };
    rsx! {
        div { class: "bg-interactive-hover rounded-t-lg px-4 py-2 flex items-center justify-between border-b border-tint/[0.06]",
            div { class: "flex items-center gap-1 text-[14px] text-txt-message truncate",
                span { class: "opacity-60", {texts.get("chat:composer.replyingTo")} }
                span { class: "font-bold", {name} }
            }
            button {
                r#type: "button",
                class: "text-txt-tertiary hover:text-txt-primary transition-colors touch-hit",
                "aria-label": texts.get("chat:composer.cancelReply"),
                onclick: move |_| drafts.reply_to(talk.place, None),
                Icon { shape: CLOSE, size: 16 }
            }
        }
    }
}

#[component]
fn Writer(
    placeholder: String,
    /// All of it, which the pickers lie above.
    whole: ReadSignal<Option<Handle>>,
) -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let host = use_host();
    let mut talk = use_talk();
    let lister: Lister = use_context();
    let drafts: Drafts = use_context();
    let place = talk.place;

    let transfers = use_transfers();
    let attach = use_attach();
    let layers = use_layers();
    let gifs: GifSearch = use_context();
    let mut field = use_signal(|| None::<Rc<MountedData>>);
    let mut choosing = use_signal(|| None::<Tab>);
    use_drop(move || layers.set_home(None));
    // In the draft, not in what is shown.
    let mut caret = use_signal(|| drafts.peek(place).text.len());
    let mut scroll = use_signal(|| 0.0_f32);
    let mut told_at = use_signal(|| 0_i64);

    let text = use_memo(move || drafts.read(place).text);
    let shown = use_view(move |world| shown_as(world, place, &text.read(), &owner_name(texts)));
    let shown = use_memo(use_reactive!(|shown| shown.unwrap_or_default()));
    let commands = use_commands(text);
    let picker = use_picker(text, caret);
    let mut picked = use_signal(|| 0_usize);
    // The `@` for which the list was closed.
    let mut closed = use_signal(|| None::<usize>);
    let open = use_memo(move || picker().filter(|picker| closed() != Some(picker.at)));

    // Writes into the field itself, and puts the caret where it belongs.
    let put = use_callback({
        let host = Rc::clone(&host);
        move |(draft, at): (String, usize)| {
            let known = desk.known.peek();
            let Some(world) = known.as_ref() else {
                return;
            };
            let next = shown_as(world, place, &draft, &owner_name(texts));
            drop(known);
            if let Some(field) = &*field.peek() {
                host.write(field, &next.text, next.to_shown(at));
            }
            drafts.write(place, draft);
            caret.set(at);
        }
    });
    // Follows the caret when only that moved.
    let follow = use_callback({
        let host = Rc::clone(&host);
        move |()| {
            let state = field.peek().as_ref().and_then(|field| host.field(field));
            if let Some(state) = state {
                let at = shown.peek().to_draft(state.selection.end);
                if *caret.peek() != at {
                    caret.set(at);
                }
                #[expect(clippy::float_cmp, reason = "the same number unless it was scrolled")]
                if *scroll.peek() != state.scroll {
                    scroll.set(state.scroll);
                }
            }
        }
    });
    let pick = use_callback(move |candidate: Candidate| {
        let Some(picker) = open.peek().clone() else {
            return;
        };
        let mut draft = text.peek().clone();
        let token = candidate.token();
        draft.replace_range(picker.at..*caret.peek(), &token);
        picked.set(0);
        put.call((draft, picker.at + token.len()));
    });
    // A command that was pasted gets its spaces once it is known to be one.
    use_effect(move || {
        let spaced = commands.arrived(&text.peek(), *caret.peek());
        if let Some(spaced) = spaced {
            put.call(spaced);
        }
    });
    let send = use_callback(move |()| {
        if send(desk, (drafts, transfers), talk.rights.peek().kind, place) {
            put.call((String::new(), 0));
            lister.return_to_present();
        }
    });
    let clear = use_callback(move |()| {
        drafts.take(place);
        put.call((String::new(), 0));
    });
    let submit = use_callback(move |()| {
        commands.close();
        // The next message follows, so the keyboard of a phone stays.
        if let Some(field) = field.peek().clone() {
            spawn(async move {
                // Fails only if the conversation was left already.
                let _ = field.set_focus(true).await;
            });
        }
        let draft = drafts.peek(place);
        if !draft.files.is_empty() || !Commands::may_be_given(&draft.text) {
            return send.call(());
        }
        spawn(async move {
            match commands.give(drafts, clear).await {
                Given::Nothing => send.call(()),
                Given::Back(draft) => {
                    let end = draft.len();
                    put.call((draft, end));
                }
                Given::Kept | Given::Done => {}
            }
        });
    });

    let choose = use_callback({
        let host = Rc::clone(&host);
        move |picked: Picked| match picked {
            Picked::Emoji(emoji) => {
                let shown = shown.peek();
                let selected = field.peek().as_ref().and_then(|field| host.field(field));
                let selected = selected.map_or(0..0, |state| state.selection);
                let from = shown.to_draft(selected.start);
                let to = shown.to_draft(selected.end).max(from);
                drop(shown);
                let mut draft = text.peek().clone();
                draft.replace_range(from..to, &emoji);
                put.call((draft, from + emoji.len()));
            }
            Picked::Message(message) => {
                // Somebody can send several stickers, but one picture.
                if *choosing.peek() == Some(Tab::Gifs) {
                    choosing.set(None);
                }
                if let Some(kind) = talk.rights.peek().kind {
                    let message = Outgoing::new((kind, place), message, None, now_ms());
                    desk.change(|world| world.send(message));
                    lister.return_to_present();
                }
            }
        }
    });
    let mut toggle = move |tab| {
        let next = Some(tab).filter(|tab| *choosing.peek() != Some(*tab));
        choosing.set(next);
    };

    // Somebody who opens a conversation, or answers something, wants to write. With a finger
    // that would bring up the keyboard over what they came to read.
    let layout = use_layout();
    let is_editing = use_memo(move || talk.editing.read().is_some());
    let answers = use_memo(move || drafts.read(place).reply_to.map(|it| it.id));
    let focus_host = Rc::clone(&host);
    use_effect(move || {
        let _ = answers();
        if is_editing() || layout.is_touched() || layout.is_pocket() {
            return;
        }
        if let Some(field) = field() {
            let host = Rc::clone(&focus_host);
            spawn(async move {
                sleep(FRAME).await;
                {
                    let shown = shown.peek();
                    host.write(&field, &shown.text, shown.to_shown(*caret.peek()));
                }
                // Fails only if the conversation was left already.
                let _ = field.set_focus(true).await;
            });
        }
    });

    // Something was written into it from elsewhere, for somebody to go on with.
    let called_host = Rc::clone(&host);
    use_effect(move || {
        if (talk.called)() == 0 {
            return;
        }
        let Some(field) = field.peek().clone() else {
            return;
        };
        let host = Rc::clone(&called_host);
        spawn(async move {
            sleep(FRAME).await;
            let end = text.peek().len();
            caret.set(end);
            {
                let shown = shown.peek();
                host.write(&field, &shown.text, shown.to_shown(end));
            }
            // Fails only if the conversation was left already.
            let _ = field.set_focus(true).await;
        });
    });

    let length = length(&text.read());
    let is_too_long = length > MAX_MESSAGE_LENGTH;
    let can_attach = talk.rights.read().can_attach;
    // How many files there are, whether one is on its way, and how many did not get there.
    let files = use_memo(move || {
        let staged = attach.staged();
        let failed = staged.iter().filter(|file| file.state.is_lost()).count();
        let is_busy = staged.iter().any(|file| file.state.is_on_its_way());
        (staged.len(), is_busy, failed)
    });
    let (file_count, is_uploading, failed) = files();
    let has_something = length > 0 || file_count > 0;
    let input_host = Rc::clone(&host);
    let (key_host, attach_host) = (Rc::clone(&host), Rc::clone(&host));
    rsx! {
        div {
            class: "relative overflow-visible",
            // One can write on while choosing emojis.
            onmousedown: move |event| {
                if matches!(&*choosing.peek(), Some(Tab::Emojis | Tab::Gifs)) {
                    event.stop_propagation();
                    layers.press_opener(whole.peek().as_ref());
                }
            },
            for picker in open() {
                Floating { key: "{picker.at}", field, is_pocket: layout.is_pocket(),
                    Candidates {
                        is_pocket: layout.is_pocket(),
                        selected: picked().min(picker.candidates.len().saturating_sub(1)),
                        candidates: picker.candidates,
                        onpick: pick,
                    }
                }
            }
            Popover { commands, draft: text, onwrite: put }
            Staged {}
            div { class: "flex items-center gap-1 desktop:gap-0 pl-2 desktop:pl-[10px] pr-2 desktop:pr-1",
                if can_attach {
                    Tool {
                        shape: ATTACH,
                        name: texts.get("chat:composer.attachFile"),
                        says: texts.get("chat:composer.attachFile"),
                        onclick: move |()| attach.choose(&attach_host),
                    }
                }
                div { class: "relative flex-1 min-w-0 max-h-[300px] overflow-hidden",
                    Mirror { commands, draft: text, shown, scroll: scroll() }
                    textarea {
                        class: "{TEXT} absolute inset-0 h-full resize-none bg-transparent outline-none text-transparent caret-txt-primary placeholder:text-txt-tertiary placeholder:truncate",
                        dir: "auto",
                        value: "{shown.read().text}",
                        placeholder,
                        "aria-label": texts.get("chat:composer.sendMessage"),
                        onmounted: move |event| {
                            // On a phone the keyboard would come out with every menu that closes.
                            if !layout.is_touched() {
                                layers.set_home(Some(event.data()));
                            }
                            field.set(Some(event.data()));
                        },
                        oninput: move |event| {
                            let next = event.value();
                            let state = field.peek().as_ref().and_then(|it| input_host.field(it));
                            let end = state.map_or(next.len(), |state| state.selection.end);
                            let (draft, end) = shown.peek().update(&next, end);
                            let before = text.peek().clone();
                            let changed = commands.typed(&before, draft, end);
                            picked.set(0);
                            closed.set(None);
                            put.call(changed);
                            follow.call(());
                            tell_typing(desk, talk.rights.peek().kind, place, &next, &mut told_at);
                        },
                        onkeydown: move |event| {
                            let is_plain = event.modifiers().is_empty();
                            let key = event.key();
                            let draft = text.peek().clone();
                            match commands.press(&key, &draft) {
                                Pressed::Nothing => {}
                                Pressed::Done => return event.prevent_default(),
                                Pressed::Wrote(draft, at) => {
                                    put.call((draft, at));
                                    return event.prevent_default();
                                }
                            }
                            if let Some(picker) = &*open.peek() {
                                let last = picker.candidates.len() - 1;
                                let now = (*picked.peek()).min(last);
                                match key {
                                    Key::Named(NamedKey::ArrowDown) => picked.set((now + 1).min(last)),
                                    Key::Named(NamedKey::ArrowUp) => picked.set(now.saturating_sub(1)),
                                    Key::Named(NamedKey::Enter | NamedKey::Tab) => {
                                        pick.call(picker.candidates[now].clone());
                                    }
                                    Key::Named(NamedKey::Escape) => closed.set(Some(picker.at)),
                                    _ => return,
                                }
                                return event.prevent_default();
                            }
                            match key {
                                // The field takes the text, if there is one.
                                Key::Character(letter)
                                    if letter.eq_ignore_ascii_case("v")
                                        && event.modifiers() == command(&*key_host)
                                        && talk.rights.peek().can_attach =>
                                {
                                    attach.paste(&key_host);
                                }
                                Key::Named(NamedKey::Enter) if !event.modifiers().shift() => {
                                    event.prevent_default();
                                    submit.call(());
                                }
                                Key::Named(NamedKey::ArrowUp) if is_plain => {
                                    let draft = drafts.peek(place);
                                    if draft != Draft::default() {
                                        return;
                                    }
                                    let last = desk.known.peek().as_ref().and_then(|world| last_own(world, place));
                                    if last.is_some() {
                                        event.prevent_default();
                                        talk.editing.set(last);
                                    }
                                }
                                _ => {}
                            }
                        },
                        onkeyup: move |_| follow.call(()),
                        onclick: move |_| follow.call(()),
                        onwheel: move |_| follow.call(()),
                    }
                }
                if is_uploading {
                    div {
                        class: "p-3 text-txt-tertiary",
                        title: texts.get("chat:composer.uploading"),
                        "aria-label": texts.get("chat:composer.uploadingLabel"),
                        Spinner { size: 20 }
                    }
                }
                if failed > 0 {
                    span {
                        class: "text-[12px] font-medium text-accent-rose px-1 flex-shrink-0",
                        title: texts.get("chat:composer.failedHint"),
                        {texts.count("chat:composer.failedCount", failed as u64)}
                    }
                }
                if length > COUNT_FROM {
                    span {
                        class: "text-[12px] font-medium tabular-nums flex-shrink-0 px-1",
                        class: if is_too_long { "text-accent-rose" } else { "text-txt-tertiary" },
                        {left(length)}
                    }
                }
                div {
                    class: "flex items-center flex-shrink-0",
                    // A press on one of them does not close what the other one opened.
                    onmousedown: move |event| {
                        event.stop_propagation();
                        layers.press_opener(whole.peek().as_ref());
                    },
                    if gifs.is_there() {
                        Tool {
                            shape: GIF,
                            name: texts.get("chat:composer.gif"),
                            says: texts.get("chat:composer.gifPicker"),
                            is_open: choosing() == Some(Tab::Gifs),
                            onclick: move |()| toggle(Tab::Gifs),
                        }
                    }
                    Tool {
                        shape: EMOJI,
                        name: texts.get("chat:composer.emoji"),
                        says: texts.get("chat:composer.emojiPicker"),
                        is_open: choosing() == Some(Tab::Emojis),
                        onclick: move |()| toggle(Tab::Emojis),
                    }
                }
                if let (Some(at), Some(_)) = (whole(), choosing()) {
                    InputPicker { at, tab: choosing, onpick: choose }
                }
                if has_something && !is_too_long && failed == 0 {
                    button {
                        r#type: "button",
                        class: "w-10 h-10 desktop:w-[34px] desktop:h-[34px] touch:w-10 touch:h-10 flex items-center justify-center rounded-[6px] bg-accent-primary hover:bg-accent-primary-hover text-white transition-all duration-150 flex-shrink-0",
                        "aria-label": texts.get("chat:composer.sendMessage"),
                        title: texts.get("chat:composer.send"),
                        onmousedown: move |event| event.prevent_default(),
                        onclick: move |_| submit.call(()),
                        Icon { shape: SEND, size: 16 }
                    }
                }
            }
        }
    }
}

/// A button next to the field.
#[component]
fn Tool(
    shape: &'static str,
    name: String,
    says: String,
    #[props(default)] is_open: bool,
    onclick: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "w-10 h-10 desktop:w-[34px] desktop:h-[34px] touch:w-10 touch:h-10 flex items-center justify-center rounded-[6px] transition-colors flex-shrink-0",
            class: if is_open { "text-accent-primary" } else { "text-txt-tertiary hover:text-txt-secondary" },
            title: name,
            "aria-label": says,
            onclick: move |_| onclick.call(()),
            Icon { shape, size: 18 }
        }
    }
}

/// Puts the list above the field, where the caret was when it opened. On a phone it is as
/// wide as the screen.
#[component]
fn Floating(field: Signal<Option<Rc<MountedData>>>, is_pocket: bool, children: Element) -> Element {
    let host = use_host();
    let mut left = use_signal(|| None::<f64>);
    use_future(move || {
        let host = Rc::clone(&host);
        async move {
            sleep(FRAME).await;
            let Some(field) = field.peek().clone() else {
                return;
            };
            let caret = host.field(&field).map_or(0.0, |state| state.caret_x);
            let Ok(around) = measure::around(&field).await else {
                return;
            };
            let most = (around.width() - LIST_WIDTH).max(0.0);
            left.set(Some(f64::from(caret).min(most)));
        }
    });
    let Some(left) = left() else {
        return rsx! {};
    };
    if is_pocket {
        return rsx! {
            div { class: "absolute -left-2 -right-2 bottom-full mb-1 z-[120]", {children} }
        };
    }
    rsx! {
        div {
            class: "absolute bottom-full mb-1 w-[280px] z-[120]",
            style: "left:{left}px",
            {children}
        }
    }
}

fn owner_name(texts: Texts) -> String {
    texts.get("spaces:members.groups.owner")
}

/// A draft with the names of whom it mentions.
fn shown_as(world: &World, place: ConversationId, draft: &str, owner: &str) -> Shown {
    let name = |mentioned| match mentioned {
        Mentioned::Known(named) => Some(named.name),
        Mentioned::Unknown(_) => None,
    };
    Shown::new(
        draft,
        |id| name(mentioned_person(world, place, id)),
        |role| name(mentioned_role(world, place, role, owner)),
    )
}

/// Who can be meant by what is typed after the last `@`.
fn use_picker(text: Memo<String>, caret: Signal<usize>) -> Memo<Option<Picker>> {
    let texts = use_texts();
    let talk = use_talk();
    let known: Known = use_context();
    let sight = use_viewers();
    use_memo(move || {
        let text = text.read();
        let (at, typed) = typed_name(&text, caret())?;
        let known = known.read();
        let sight = sight.read();
        let candidates = candidates(
            known.as_ref()?,
            talk.place,
            typed,
            sight.of(talk.place),
            talk.rights.read().can_mention_all,
            texts,
        );
        (!candidates.is_empty()).then_some(Picker { at, candidates })
    })
}

/// Sends the draft. Returns whether there was something to send.
fn send(
    desk: Desk,
    (drafts, transfers): (Drafts, Transfers),
    kind: Option<Kind>,
    place: ConversationId,
) -> bool {
    let draft = drafts.peek(place);
    let text = draft.text.trim().to_owned();
    // One that was taken off the list is not missed, but one that failed is.
    let files = draft.files.iter().filter(|id| transfers.is_there(**id));
    let Some(files) = files
        .map(|id| transfers.enclosed(*id))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let is_empty = text.is_empty() && files.is_empty();
    let Some(kind) = kind.filter(|_| !is_empty && length(&text) <= MAX_MESSAGE_LENGTH) else {
        return false;
    };
    let reply_to = drafts.take(place).reply_to;
    let message = Outgoing::new((kind, place), text, reply_to, now_ms()).with_files(files);
    desk.change(|world| world.send(message));
    true
}

fn tell_typing(
    desk: Desk,
    kind: Option<Kind>,
    place: ConversationId,
    text: &str,
    told_at: &mut Signal<i64>,
) {
    let now = now_ms();
    if text.is_empty() || now - *told_at.peek() < TYPING_EVERY_MS {
        return;
    }
    told_at.set(now);
    desk.say(match kind {
        Some(Kind::Direct) => ClientEvent::DmTypingStart {
            dm_channel_id: place,
        },
        Some(Kind::Channel) => ClientEvent::TypingStart { channel_id: place },
        None => return,
    });
}

/// The last message somebody wrote themself and can change.
fn last_own(world: &World, place: ConversationId) -> Option<MessageId> {
    let me = AuthorId::Account(world.me().id);
    let history = world.history(place)?;
    let own = history.messages().iter().rev().find(|it| {
        let text = it.content.as_deref().unwrap_or_default();
        it.kind == MessageKind::User && it.user_id == me && sticker_address(text).is_none()
    });
    own.map(|it| it.id)
}

/// How long a draft is, as the server counts.
fn length(draft: &str) -> usize {
    draft.trim().encode_utf16().count()
}

/// How many characters are left, below nothing if there are too many.
fn left(length: usize) -> String {
    match MAX_MESSAGE_LENGTH.checked_sub(length) {
        Some(left) => left.to_string(),
        None => format!("-{}", length - MAX_MESSAGE_LENGTH),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_can_be_less_than_nothing() {
        assert_eq!(left(3990), "10");
        assert_eq!(left(4000), "0");
        assert_eq!(left(4003), "-3");
    }
}
