//! A message, with everything that can be done with it.

use std::rc::Rc;

use dioxus::{core::current_scope_id, prelude::*};
use veyvox_client::time::sleep;
use veyvox_client::world::{
    history::Shared,
    outbox::{Outgoing, Sending, UploadId},
};
use veyvox_domain::ids::MessageId;
use veyvox_locale::{DateStyle, Piece};
use veyvox_protocol::{Embed, Message, sticker_address};

use super::{
    Jump, Rights,
    attach::Underway,
    files::File,
    menu::{
        ADD_REACTION, About, Doing, EDIT, Enlarge, Pointed, QUICK_REACTIONS, REPLY, Subject, Thing,
        toggle, use_doing,
    },
    people::{Head, Named, means_me},
    poke::shows_picture,
    previews::{Preview, card_text},
    reactions::Reactions,
    rich::Rich,
    use_part, use_talk,
};
use crate::{
    app::use_is_light,
    clock::use_when,
    desk::use_desk,
    host::{FRAME, use_host},
    layers::{At, Handle, use_layers, use_text_menu},
    parts::{Avatar, BotBadge, Icon, readable, shapes},
    people::Opener,
    pick::ReactionPicker,
    text::emoji::with_emojis_in_source,
    texts::use_texts,
    transfers::use_transfers,
};

const PICTURE: u16 = 40;
/// How many of the quick reactions are in the bar above a message.
const AT_HAND: usize = 3;
const ACTION: &str = "w-7 h-7 flex-shrink-0 flex items-center justify-center rounded-lg transition-colors touch:w-10 touch:h-10";
/// In a box of 20.
const FAILED: &str = "M10 2a8 8 0 100 16 8 8 0 000-16zm0 4a.875.875 0 01.875.875v4a.875.875 0 11-1.75 0v-4A.875.875 0 0110 6zm0 8.25a1 1 0 100-2 1 1 0 000 2z";

/// A message of the conversation.
#[component]
pub(super) fn Row(
    message: Shared,
    has_head: bool,
    /// The poke for which the picture of its author shakes.
    #[props(!optional)]
    poke: Option<MessageId>,
) -> Element {
    let texts = use_texts();
    let talk = use_talk();
    let when = use_when(message.created_at);
    let mut is_hovered = use_signal(|| false);
    let mut reacting = use_signal(|| None::<At>);
    let mut row = use_signal(|| None::<Rc<MountedData>>);
    let doing = use_doing();
    let scope = use_hook(current_scope_id);
    let mut enlarge = use_context_provider(Enlarge::new);
    let windows = doing.windows;
    use_drop(move || windows.close_picture_of(scope));

    let shown = ReadSignal::from(use_memo(use_reactive!(|message| message)));
    let head = use_part(move |world, _| Head::of(world, &shown.read()));
    let answered = use_part(move |world, _| {
        let shown = shown.read();
        let answered = shown.reply_to.iter().flatten().next()?;
        Some(Head::of(world, answered))
    });
    let is_meant = use_part(move |world, _| means_me(world, &shown.read())).unwrap_or_default();
    let Some(head) = head else {
        return rsx! {};
    };

    let id = message.id;
    let reply = message.reply_to.clone().flatten();
    let has_head = shows_picture(&message, has_head);
    let is_editing = *talk.editing.read() == Some(id);
    let link = Form::of(&message).link(&message);
    let label = texts.fill(
        "chat:message.rowLabel",
        &[("author", &head.named.name), ("time", &when)],
    );
    let subject = {
        let message = message.clone();
        move || Subject {
            message: message.clone(),
            link: link.clone(),
            row: row(),
            reacting,
        }
    };
    enlarge.set({
        let (doing, subject) = (doing.clone(), subject.clone());
        Rc::new(move |thing| doing.enlarge(scope, thing, subject()))
    });
    let open_menu = {
        let (doing, subject) = (doing.clone(), subject.clone());
        move |event: MouseEvent| doing.open_menu(&event, subject())
    };
    let onmore = {
        let doing = doing.clone();
        move |button: Handle| doing.open_menu_at(&button, subject())
    };
    let author = head.account;
    let author_menu = {
        let doing = doing.clone();
        move |event: MouseEvent| {
            if let Some(author) = author {
                doing.open_author_menu(&event, author);
            }
        }
    };
    rsx! {
        article {
            aria_label: label,
            class: "group relative flex gap-4 px-5 py-[3px] transition-colors",
            class: if has_head { "mt-[1.0625rem]" },
            class: if is_meant {
                "bg-accent-amber/10 border-l-2 border-l-accent-amber hover:bg-accent-amber/15"
            } else {
                "hover:bg-tint/[0.025]"
            },
            onmounted: move |event| row.set(Some(event.data())),
            onmouseenter: move |_| is_hovered.set(true),
            onmouseleave: move |_| is_hovered.set(false),
            oncontextmenu: open_menu,
            if reply.is_some() {
                div { class: "absolute left-[40px] top-[-14px] w-[30px] h-[22px] border-l-2 border-t-2 border-interactive-muted rounded-tl-[6px] opacity-60" }
            }
            Side {
                head: has_head.then(|| head.clone()),
                at: message.created_at,
                poke,
                onmenu: author_menu.clone(),
            }
            div { class: "flex-1 min-w-0",
                if let (Some(reply), Some(head)) = (reply, answered.flatten()) {
                    Answered { message: reply.id, text: reply_text(&reply), head }
                }
                if has_head {
                    Name { head, when, onmenu: author_menu }
                }
                if is_editing {
                    Edit { id, content: message.content.clone().unwrap_or_default() }
                } else {
                    div { class: "flex flex-col gap-1",
                        Body { message: message.clone() }
                        if !message.attachments.is_empty() {
                            div { class: "mt-1 grid gap-2",
                                for file in message.attachments.clone() {
                                    File { key: "{file.id}", file }
                                }
                            }
                        }
                        Reactions {
                            message: message.clone(),
                            ontoggle: {
                                let message = message.clone();
                                move |emoji| toggle(doing.desk, talk, &message, emoji)
                            },
                            onmenu: {
                                let doing = doing.clone();
                                move |(event, address): (MouseEvent, String)| {
                                    doing.open_sticker_menu(&event, &address);
                                }
                            },
                        }
                    }
                }
            }
            if (is_hovered() || reacting().is_some()) && !is_editing {
                Actions { message: message.clone(), doing: doing.clone(), reacting, onmore }
            }
            if let Some(at) = reacting() {
                ReactionPicker {
                    at,
                    onclose: move |()| reacting.set(None),
                    onpick: {
                        let desk = doing.desk;
                        move |emoji| {
                            reacting.set(None);
                            toggle(desk, talk, &message, emoji);
                        }
                    },
                }
            }
        }
    }
}

fn reply_text(message: &Message) -> String {
    let content = message.content.clone().filter(|text| !text.is_empty());
    content.unwrap_or_else(|| card_text(&message.embeds))
}

/// What is left of a message: the picture, or only the time.
#[component]
fn Side(
    #[props(!optional)] head: Option<Head>,
    at: i64,
    #[props(default)] poke: Option<MessageId>,
    onmenu: Option<EventHandler<MouseEvent>>,
) -> Element {
    let texts = use_texts();
    let talk = use_talk();
    rsx! {
        div { class: "w-10 flex-shrink-0 flex items-start justify-start",
            if let Some(head) = head {
                Opener {
                    user: head.account,
                    place: talk.place,
                    class: "block mt-0.5 relative",
                    onmenu,
                    div { class: if poke.is_some() { "animate-poked" },
                        Avatar {
                            picture: head.picture,
                            name: head.named.name,
                            id: head.id,
                            color: head.color,
                            size: PICTURE,
                        }
                    }
                    for poke in poke {
                        span {
                            key: "{poke}",
                            "aria-hidden": "true",
                            class: "absolute -right-5 top-1 text-2xl pointer-events-none z-10 animate-pokes",
                            "👈"
                        }
                    }
                }
            } else {
                span { class: "text-[11px] text-txt-tertiary opacity-0 group-hover:opacity-100 select-none w-full text-right whitespace-nowrap leading-[1.375rem]",
                    {texts.date(at, DateStyle::Time)}
                }
            }
        }
    }
}

/// The colour of a name, as a style.
fn use_color(named: &Named) -> String {
    let is_light = use_is_light();
    match &named.color {
        Some(color) => format!("color:{}", readable(color, is_light())),
        None => "color:rgb(var(--text-message))".to_owned(),
    }
}

#[component]
fn Name(head: Head, when: String, onmenu: Option<EventHandler<MouseEvent>>) -> Element {
    let texts = use_texts();
    let talk = use_talk();
    let color = use_color(&head.named);
    let line = if head.account.is_some() {
        "hover:underline"
    } else {
        ""
    };
    rsx! {
        div { class: "flex items-baseline gap-2 mb-0.5 min-w-0",
            // As high as a line of the text around it.
            span { class: if head.account.is_some() { "block" } else { "flex" },
                Opener {
                    user: head.account,
                    place: talk.place,
                    class: "inline-flex items-center gap-0.5 font-semibold text-[15px] leading-tight {line}",
                    style: color,
                    onmenu,
                    {head.named.name}
                }
            }
            if let Some(own_name) = head.webhook {
                span {
                    title: own_name,
                    class: "inline-flex items-center px-1.5 py-0.5 rounded-full text-[10px] font-semibold border-2 border-purple-500 text-purple-500 leading-none ml-1",
                    {texts.get("chat:message.webhook")}
                }
            }
            if head.is_bot {
                BotBadge {}
            }
            span { class: "text-[11px] text-txt-tertiary leading-tight whitespace-nowrap flex-shrink-0 hover:cursor-default",
                {when}
            }
        }
    }
}

/// The message that is answered, in one line. Leads to it.
#[component]
fn Answered(message: MessageId, text: String, head: Head) -> Element {
    let texts = use_texts();
    let jump = use_context::<Jump>();
    let color = use_color(&head.named);
    rsx! {
        button {
            r#type: "button",
            onclick: move |_| jump.to(message),
            class: "group/reply flex items-center gap-1 max-w-full min-w-0 mb-1 ml-[-8px] pl-1 pr-1.5 rounded-md text-left opacity-80 hover:opacity-100 focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-accent-primary/60 transition-opacity cursor-pointer",
            span { class: "sr-only", {texts.get("chat:message.reply.jump")} }
            Avatar {
                picture: head.picture,
                name: head.named.name.clone(),
                id: head.id,
                color: head.color,
                size: 16,
            }
            span {
                class: "inline-flex items-center gap-0.5 text-[14px] font-bold text-txt-primary whitespace-nowrap flex-shrink-0",
                dir: "auto",
                style: color,
                {head.named.name}
            }
            span { class: "text-[14px] text-txt-message truncate max-w-[400px] group-hover/reply:text-txt-primary transition-colors",
                InOneLine { text }
            }
        }
    }
}

/// A text without its formatting, but with the names of whom it mentions.
#[component]
fn InOneLine(text: String) -> Element {
    use veyvox_domain::mentions::{Part, parts};

    use super::{
        people::everyone,
        rich::{Badge, Person, Role},
    };

    let texts = use_texts();
    let talk = use_talk();
    if sticker_address(&text).is_some() {
        return rsx! {
            {texts.get("chat:stickers.sticker")}
        };
    }
    rsx! {
        for (index , part) in parts(&text).enumerate() {
            Fragment { key: "{index}",
                match part {
                    Part::Text(text) => rsx! {
                        {with_emojis_in_source(text)}
                    },
                    Part::User(id, _) => rsx! {
                        Person { place: talk.place, id, is_still: true }
                    },
                    Part::Role(role, _) => rsx! {
                        Role { place: talk.place, role }
                    },
                    Part::Everyone(word) => rsx! {
                        Badge { named: everyone(word.to_owned()) }
                    },
                }
            }
        }
    }
}

/// How a text is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// Nothing but the address of a moving picture.
    Moving,
    /// Nothing but the address of a picture that has a preview.
    Picture,
    Sticker,
    Text,
}

impl Form {
    fn of(message: &Message) -> Self {
        let text = message.content.as_deref().unwrap_or_default();
        let shows = |embed: &Embed| embed.embed_type == "image" && embed.url == text.trim();
        if message.webhook_id.is_none() && is_moving_picture(text.trim()) {
            Self::Moving
        } else if message.embeds.iter().any(shows) {
            Self::Picture
        } else if message.webhook_id.is_none() && sticker_address(text).is_some() {
            Self::Sticker
        } else {
            Self::Text
        }
    }

    /// The address that is not shown, only what is there.
    fn link(self, message: &Message) -> Option<String> {
        let text = message.content.as_deref().unwrap_or_default().trim();
        matches!(self, Self::Moving | Self::Picture).then(|| text.to_owned())
    }
}

/// Whether this is the address of a moving picture of a service that offers them.
pub(super) fn is_moving_picture(address: &str) -> bool {
    let Some((host, path)) = address
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
    else {
        return false;
    };
    if path.is_empty() || path.contains('\n') {
        return false;
    }
    if matches!(host, "media.tenor.com" | "static.klipy.com") {
        return true;
    }
    let is_giphy = host.strip_suffix(".giphy.com").is_some_and(|name| {
        let number = name.strip_prefix("media");
        name == "i" || number.is_some_and(|it| it.chars().all(|it| it.is_ascii_digit()))
    });
    let file = path.split_once('?').map_or(path, |(file, _)| file);
    is_giphy
        && !path.contains(char::is_whitespace)
        && [".gif", ".webp"].iter().any(|end| file.ends_with(end))
}

/// What a message says.
#[component]
fn Body(message: Shared) -> Element {
    let texts = use_texts();
    let pointed: Pointed = use_context();
    let enlarge: Enlarge = use_context();
    let form = Form::of(&message);
    let text = message.content.clone().unwrap_or_default();
    let sticker = sticker_address(&text).filter(|_| form == Form::Sticker);
    let sticker = sticker.map(str::to_owned);
    let place = message.place.channel_id;
    let is_edited = message.edited_at.is_some() && form != Form::Moving;
    let has_previews = matches!(form, Form::Picture | Form::Text) && !message.embeds.is_empty();
    rsx! {
        match form {
            Form::Moving => rsx! {
                div { class: "mt-1 max-w-[400px]",
                    img {
                        src: text.trim(),
                        alt: texts.get("chat:message.gifAlt"),
                        onclick: {
                            let address = text.trim().to_owned();
                            move |_| enlarge.call(Thing::picture(&address))
                        },
                        oncontextmenu: {
                            let address = text.trim().to_owned();
                            move |_| pointed.at(Thing::picture(&address))
                        },
                        class: "max-w-full max-h-[300px] rounded-lg cursor-pointer",
                    }
                }
            },
            Form::Picture => rsx! {},
            Form::Sticker | Form::Text if text.is_empty() => rsx! {},
            Form::Sticker | Form::Text => rsx! {
                div { class: "text-txt-message text-[15px] leading-[1.5] break-words whitespace-pre-wrap", dir: "auto",
                    if let Some(address) = sticker {
                        img {
                            src: "{address}",
                            alt: texts.get("chat:stickers.sticker"),
                            class: "max-w-[240px] max-h-[240px] object-contain cursor-pointer",
                            onclick: {
                                let address = address.clone();
                                move |_| enlarge.call(Thing::sticker(&address))
                            },
                            oncontextmenu: move |_| pointed.at(Thing::sticker(&address)),
                        }
                    } else {
                        Rich { content: text, place }
                    }
                    if is_edited {
                        span { class: "text-[10px] text-txt-tertiary ml-1 select-none font-medium",
                            {texts.get("chat:message.edited")}
                        }
                    }
                }
            },
        }
        if has_previews {
            div { class: "flex flex-col gap-2 mt-1",
                for embed in message.embeds.clone() {
                    Preview { key: "{embed.id}", embed, place }
                }
            }
        }
        if is_edited && form == Form::Picture {
            span { class: "text-[10px] text-txt-tertiary select-none font-medium",
                {texts.get("chat:message.edited")}
            }
        }
    }
}

/// Changes the text of an own message.
#[component]
fn Edit(id: MessageId, content: String) -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let host = use_host();
    let mut talk = use_talk();
    let mut text = use_signal(|| content.clone());
    let text_menu = use_text_menu();
    let save = use_callback(move |()| {
        let new = text.peek().trim().to_owned();
        let kind = talk.rights.peek().kind;
        let (Some(kind), false) = (kind, new.is_empty()) else {
            return;
        };
        talk.editing.set(None);
        if new != content {
            desk.request(move |api| async move { api.edit_message(kind, id, &new).await });
        }
    });
    rsx! {
        div {
            class: "mt-1 w-full",
            oncontextmenu: move |event| {
                text_menu.open(&event);
                event.stop_propagation();
            },
            textarea {
                class: "input-standard w-full p-3 rounded-lg resize-none text-[15px] leading-[1.5] shadow-inner",
                rows: "2",
                value: "{text}",
                oninput: move |event| text.set(event.value()),
                onmounted: move |event| {
                    let host = Rc::clone(&host);
                    async move {
                        sleep(FRAME).await;
                        let end = text.peek().len();
                        host.write(&event.data(), &text.peek(), end);
                        // Fails only if the row is gone already.
                        let _ = event.set_focus(true).await;
                    }
                },
                onkeydown: move |event| {
                    let is_new_line = event.modifiers().shift();
                    match event.key() {
                        Key::Named(NamedKey::Enter) if !is_new_line => {
                            event.prevent_default();
                            save.call(());
                        }
                        Key::Named(NamedKey::Escape) => talk.editing.set(None),
                        _ => {}
                    }
                },
            }
            p { class: "text-[12px] text-txt-tertiary mt-1.5 ml-1",
                for piece in texts.pieces("chat:message.edit.hint", &[]) {
                    match piece {
                        Piece::Text(text) => rsx! {
                            {text}
                        },
                        Piece::Tagged(name, text) => rsx! {
                            button {
                                r#type: "button",
                                class: "text-txt-link hover:underline",
                                onclick: move |_| {
                                    if name == "save" {
                                        save.call(());
                                    } else {
                                        talk.editing.set(None);
                                    }
                                },
                                {text}
                            }
                        },
                        Piece::Break => rsx! {},
                    }
                }
            }
        }
    }
}

/// What is done most with a message, above its right corner. Everything else is in its menu.
#[component]
fn Actions(
    message: Shared,
    doing: Doing,
    /// Where the emojis to react with are, if they are open.
    reacting: Signal<Option<At>>,
    /// Opens the menu of the message at this button.
    onmore: Callback<Handle>,
) -> Element {
    let texts = use_texts();
    let desk = doing.desk;
    let mut talk = use_talk();
    let mut reacting = reacting;
    let layers = use_layers();
    let mut add_button = use_signal(|| None::<Handle>);
    let mut more_button = use_signal(|| None::<Handle>);
    let shown = ReadSignal::from(use_memo(use_reactive!(|message| message)));
    let about = use_part(move |world, _| About::of(world, &shown.read())).unwrap_or_default();

    let Rights {
        can_react,
        can_send,
        ..
    } = *talk.rights.read();
    let can_edit = about.is_mine && Form::of(&message) != Form::Sticker;
    let id = message.id;
    let answer = message.clone();
    rsx! {
        div { class: "absolute -top-5 right-4 z-10 flex items-center gap-0.5 p-1 glass rounded-xl",
            if can_react {
                // Under a finger they are in the menu.
                div { class: "flex items-center gap-0.5 pr-1 mr-0.5 border-r border-tint/[0.06] touch:hidden",
                    for emoji in QUICK_REACTIONS.into_iter().take(AT_HAND) {
                        button {
                            key: "{emoji}",
                            r#type: "button",
                            class: "{ACTION} hover:bg-interactive-hover text-[15px] leading-none",
                            onclick: {
                                let message = message.clone();
                                move |_| toggle(desk, talk, &message, emoji.to_owned())
                            },
                            {emoji}
                        }
                    }
                }
                Action {
                    shape: ADD_REACTION,
                    name: texts.get("common:actions.addReaction"),
                    onmounted: move |handle| add_button.set(Some(handle)),
                    onpress: move |()| layers.press_opener(add_button.peek().as_ref()),
                    onclick: move |()| {
                        let is_open = reacting.peek().is_some();
                        reacting.set(add_button().filter(|_| !is_open).map(At::Element));
                    },
                }
            }
            if can_send {
                Action {
                    shape: REPLY,
                    name: texts.get("common:actions.reply"),
                    onclick: move |()| doing.reply_to(&answer),
                }
            }
            if can_edit {
                Action {
                    shape: EDIT,
                    name: texts.get("common:actions.edit"),
                    onclick: move |()| talk.editing.set(Some(id)),
                }
            }
            Action {
                shape: shapes::MORE,
                name: texts.get("chat:preview.more"),
                onmounted: move |handle| more_button.set(Some(handle)),
                onclick: move |()| {
                    if let Some(button) = more_button() {
                        onmore.call(button);
                    }
                },
            }
        }
    }
}

#[component]
fn Action(
    shape: &'static str,
    name: String,
    #[props(default)] onmounted: Option<Callback<Handle>>,
    /// For a button that opens something: what is open would go with the press, and come back
    /// with the click.
    #[props(default)]
    onpress: Option<Callback<()>>,
    onclick: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "{ACTION} text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover",
            title: "{name}",
            aria_label: "{name}",
            onmounted: move |event| {
                if let Some(onmounted) = onmounted {
                    onmounted.call(Handle(event.data()));
                }
            },
            onmousedown: move |event| {
                if let Some(onpress) = onpress {
                    event.stop_propagation();
                    onpress.call(());
                }
            },
            onclick: move |_| onclick.call(()),
            Icon { shape, size: 18 }
        }
    }
}

/// A message that is not with the server yet.
#[component]
pub(super) fn OutgoingRow(message: Outgoing, has_head: bool) -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let talk = use_talk();
    let when = use_when(message.created_at);
    let head = use_part(Head::mine);
    let reply = message.reply_to.clone();
    let shown = ReadSignal::from(use_memo(use_reactive!(|reply| reply)));
    let answered = use_part(move |world, _| {
        let shown = shown.read();
        shown.as_ref().map(|answered| Head::of(world, answered))
    });
    let Some(head) = head else {
        return rsx! {};
    };
    let has_head = has_head || message.reply_to.is_some();
    let transfers = use_transfers();
    let uploads: Vec<UploadId> = message.files.iter().map(|file| file.upload).collect();
    let shown_uploads = uploads.clone();
    // Those that did not get there, if there are any.
    let lost = use_memo(use_reactive!(|uploads| {
        let is_lost = |id: &UploadId| {
            let transfer = transfers.read(*id);
            transfer.is_none_or(|transfer| transfer.state.is_lost())
        };
        uploads.into_iter().filter(is_lost).collect::<Vec<_>>()
    }));
    let lost = if message.state == Sending::Uploading {
        lost()
    } else {
        Vec::new()
    };
    let is_failed = !lost.is_empty() || matches!(message.state, Sending::Failed(_));
    // What is not on the list any more cannot be sent again.
    let can_retry = lost.iter().all(|id| transfers.is_there(*id));
    let failure = if message.files.is_empty() {
        "chat:message.send.failed"
    } else {
        "chat:message.upload.failed"
    };
    let (again, discarded) = (message.client_id.clone(), message.clone());
    rsx! {
        article {
            class: "group relative flex gap-4 px-5 py-[3px] transition-colors hover:bg-tint/[0.025]",
            class: if has_head { "mt-[1.0625rem]" },
            if message.reply_to.is_some() {
                div { class: "absolute left-[40px] top-[-14px] w-[30px] h-[22px] border-l-2 border-t-2 border-interactive-muted rounded-tl-[6px] opacity-60" }
            }
            Side { head: has_head.then(|| head.clone()), at: message.created_at }
            div { class: "flex-1 min-w-0",
                if let (Some(reply), Some(head)) = (&message.reply_to, answered.flatten()) {
                    Answered { message: reply.id, text: reply_text(reply), head }
                }
                if has_head {
                    Name { head, when }
                }
                div { class: "flex flex-col gap-1",
                    div { class: "text-txt-message text-[15px] leading-[1.5] break-words whitespace-pre-wrap", dir: "auto",
                        if let Some(address) = sticker_address(&message.content) {
                            img {
                                src: "{address}",
                                alt: texts.get("chat:stickers.sticker"),
                                class: "max-w-[240px] max-h-[240px] object-contain",
                            }
                        } else {
                            Rich { content: message.content, place: talk.place }
                        }
                    }
                    if !shown_uploads.is_empty() {
                        div { class: "mt-1 grid gap-2",
                            for id in shown_uploads {
                                Underway { key: "{id:?}", id }
                            }
                        }
                    }
                    if is_failed {
                        div { class: "mt-2 inline-flex items-center self-start gap-2 px-2.5 py-1.5 rounded-lg bg-accent-rose/10 border border-accent-rose/25 shadow-sm",
                            span { class: "flex items-center gap-1.5 text-[11.5px] font-medium text-accent-rose",
                                Icon { shape: FAILED, size: 13, of: 20 }
                                {texts.get(failure)}
                            }
                            span { class: "w-px h-3.5 bg-accent-rose/25", "aria-hidden": "true" }
                            if can_retry {
                                button {
                                    r#type: "button",
                                    class: "px-2 py-0.5 rounded-md text-[11.5px] font-medium text-accent-mint bg-accent-mint/10 hover:bg-accent-mint/20 transition-colors touch:min-h-10",
                                    onclick: move |_| {
                                        for id in &lost {
                                            transfers.resume(*id);
                                        }
                                        desk.change(|world| world.send_again(&again));
                                    },
                                    {texts.get("common:actions.retry")}
                                }
                            }
                            button {
                                r#type: "button",
                                class: "px-2 py-0.5 rounded-md text-[11.5px] font-medium text-txt-secondary bg-surface-channel/50 hover:bg-accent-rose/15 hover:text-accent-rose transition-colors touch:min-h-10",
                                onclick: move |_| {
                                    for file in &discarded.files {
                                        transfers.remove(file.upload);
                                    }
                                    desk.change(|world| world.discard(&discarded.client_id));
                                },
                                {texts.get("chat:message.upload.discard")}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::is_moving_picture;

    #[rstest]
    #[case("https://media.tenor.com/abc/a.gif", true)]
    #[case("https://static.klipy.com/a", true)]
    #[case("https://media2.giphy.com/media/a.gif?cid=1", true)]
    #[case("https://i.giphy.com/a.webp", true)]
    #[case("https://media.giphy.com/a.mp4", false)]
    #[case("https://mediax.giphy.com/a.gif", false)]
    #[case("https://example.com/a.gif", false)]
    #[case("http://media.tenor.com/a.gif", false)]
    #[case("https://media.tenor.com/", false)]
    fn a_moving_picture_is_known_by_its_address(#[case] address: &str, #[case] is_one: bool) {
        assert_eq!(is_moving_picture(address), is_one);
    }
}
