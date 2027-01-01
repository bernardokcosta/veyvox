//! The menu of a message, and what else is done with one.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::{api::Kind, world::history::Shared};
use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_protocol::{Attachment, AuthorId, ClientEvent, sticker_address};

use super::{Rights, Talk, drafts::Drafts, people::mentionable, use_talk};
use crate::{
    account::{Line, use_api},
    desk::{Desk, use_desk},
    host::{Host, use_host},
    layers::{At, Handle, Item, Menu, action, use_menu},
    measure,
    parts::{Icon, Toasts, Tone, picture_address, shapes, use_toasts},
    people::plain,
    stickers::{Collector, use_collector},
    texts::{Texts, use_texts},
    transfers::{Transfers, use_transfers},
    windows::{Window, Windows, picture, use_windows},
};

pub(super) const QUICK_REACTIONS: [&str; 4] = ["👍", "❤️", "😂", "😮"];

// The icons of a message are outlines, in its menu and in the bar above it.
pub(super) const ADD_REACTION: &str = "M7 9.5C7 8.67 7.67 8 8.5 8s1.5.67 1.5 1.5S9.33 11 8.5 11 7 10.33 7 9.5zm5 8c2.33 0 4.31-1.46 5.11-3.5H6.89c.8 2.04 2.78 3.5 5.11 3.5zm3.5-6.5c.83 0 1.5-.67 1.5-1.5S16.33 8 15.5 8 14 8.67 14 9.5s.67 1.5 1.5 1.5zM22 1h-2v2h-2v2h2v2h2V5h2V3h-2V1zm-2 11c0 4.42-3.58 8-8 8s-8-3.58-8-8 3.58-8 8-8c1.46 0 2.82.4 4 1.08V2.84C14.77 2.3 13.42 2 11.99 2 6.47 2 2 6.48 2 12s4.47 10 9.99 10C17.52 22 22 17.52 22 12c0-1.05-.17-2.05-.47-3h-2.13c.38.93.6 1.94.6 3z";
pub(super) const REPLY: &str = "M19 19v-4q0-1.25-.875-2.125T16 12H6.825l3.6 3.6L9 17l-6-6 6-6 1.425 1.4-3.6 3.6H16q2.075 0 3.538 1.463T21 15v4h-2z";
pub(super) const EDIT: &str = "M14.06 9.02l.92.92L5.92 19H5v-.92l9.06-9.06M17.66 3c-.25 0-.51.1-.7.29l-1.83 1.83 3.75 3.75 1.83-1.83c.39-.39.39-1.02 0-1.41l-2.34-2.34c-.2-.2-.45-.29-.71-.29zm-3.6 3.19L3 17.25V21h3.75L17.81 9.94l-3.75-3.75z";
const DELETE: &str =
    "M16 9v10H8V9h8m-1.5-6h-5l-1 1H5v2h14V4h-3.5l-1-1zM18 7H6v12c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7z";
const COPY_PICTURE: &str = "M21 9v10c0 1.1-.9 2-2 2H8c-1.1 0-2-.9-2-2V5c0-1.1.9-2 2-2h7l6 6zm-2 1h-5V4H8v15h11V10zM3 15V3c0-1.1.9-2 2-2h9v2H5v12H3z";
const OPEN: &str = "M19 19H5V5h7V3H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2v-7h-2v7zM14 3v2h3.59l-9.83 9.83 1.41 1.41L19 6.41V10h2V3h-7z";
const COPY_LINK: &str = "M3.9 12c0-1.71 1.39-3.1 3.1-3.1h4V7H7c-2.76 0-5 2.24-5 5s2.24 5 5 5h4v-1.9H7c-1.71 0-3.1-1.39-3.1-3.1zM8 13h8v-2H8v2zm9-6h-4v1.9h4c1.71 0 3.1 1.39 3.1 3.1s-1.39 3.1-3.1 3.1h-4V17h4c2.76 0 5-2.24 5-5s-2.24-5-5-5z";
const COPY_SELECTED: &str = "M3 5h2V3c-1.1 0-2 .9-2 2zm0 8h2v-2H3v2zm4 8h2v-2H7v2zM3 9h2V7H3v2zm10-6h-2v2h2V3zm6 0v2h2c0-1.1-.9-2-2-2zM5 21v-2H3c0 1.1.9 2 2 2zm-2-4h2v-2H3v2zM9 3H7v2h2V3zm2 18h2v-2h-2v2zm8-8h2v-2h-2v2zm0 8c1.1 0 2-.9 2-2h-2v2zm0-12h2V7h-2v2zm0 8h2v-2h-2v2zm-4 4h2v-2h-2v2zm0-16h2V3h-2v2z";
const COPY_TEXT: &str = "M16 1H4c-1.1 0-2 .9-2 2v14h2V3h12V1zm3 4H8c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h11c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2zm0 16H8V7h11v14z";
/// What is said, with a dot.
const MARK_UNREAD: &str = "M22 6.98V16c0 1.1-.9 2-2 2H6l-4 4V4c0-1.1.9-2 2-2h10.1c-.06.32-.1.66-.1 1s.04.68.1 1H4v12h16V7.9c.74-.15 1.42-.48 2-.92zM16 3c0 1.66 1.34 3 3 3s3-1.34 3-3-1.34-3-3-3-3 1.34-3 3z";

/// The outline of a pin.
const PIN: &str = "M14 4v5c0 1.12.37 2.16 1 3H9c.65-.86 1-1.9 1-3V4h4m3-2H7c-.55 0-1 .45-1 1s.45 1 1 1h1v5c0 1.66-1.34 3-3 3v2h5.97v7l1 1 1-1v-7H19v-2c-1.66 0-3-1.34-3-3V4h1c.55 0 1-.45 1-1s-.45-1-1-1z";
const SAVE: &str = "M19 9h-4V3H9v6H5l7 7 7-7zm-8 2V5h2v6h1.17L12 13.17 9.83 11H11zm-6 7h14v2H5z";

/// Something in a message that can be saved.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Thing {
    pub(super) kind: ThingKind,
    pub(super) address: String,
    pub(super) name: String,
    /// In bytes, if it is known.
    pub(super) size: u64,
    /// Who sees it can keep it as a sticker.
    pub(super) can_be_kept: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ThingKind {
    Picture,
    Video,
    Sound,
    Other,
}

impl Thing {
    pub(super) fn of(file: &Attachment) -> Self {
        let kind = match file.mimetype.split('/').next() {
            Some("image") => ThingKind::Picture,
            Some("video") => ThingKind::Video,
            Some("audio") => ThingKind::Sound,
            _ => ThingKind::Other,
        };
        Self {
            kind,
            address: picture_address(&file.filename),
            name: file.original_name.clone(),
            size: u64::try_from(file.size).unwrap_or_default(),
            can_be_kept: kind == ThingKind::Picture,
        }
    }

    /// A picture that is nothing but an address.
    pub(super) fn picture(address: &str) -> Self {
        Self::at(ThingKind::Picture, address)
    }

    /// Something of which there is nothing but an address.
    pub(super) fn at(kind: ThingKind, address: &str) -> Self {
        let path = address.split(['?', '#']).next().unwrap_or_default();
        let name = path.rsplit('/').next().filter(|name| !name.is_empty());
        let usual = match kind {
            ThingKind::Picture => "image",
            ThingKind::Video => "video",
            ThingKind::Sound => "audio",
            ThingKind::Other => "file",
        };
        Self {
            kind,
            address: address.to_owned(),
            name: name.unwrap_or(usual).to_owned(),
            size: 0,
            can_be_kept: false,
        }
    }

    /// The sticker at this address.
    pub(super) fn sticker(address: &str) -> Self {
        Self {
            can_be_kept: true,
            ..Self::picture(address)
        }
    }

    /// Lets somebody save it.
    pub(super) fn save(&self, transfers: &Transfers) {
        transfers.save(self.address.clone(), self.name.clone(), self.size);
    }
}

/// Shows a picture of a message as large as it fits.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Enlarge(CopyValue<Option<Shower>>);

/// Shows something large.
type Shower = Rc<dyn Fn(Thing)>;

impl Enlarge {
    pub(super) fn new() -> Self {
        Self(CopyValue::new(None))
    }

    pub(super) fn set(&mut self, act: Rc<dyn Fn(Thing)>) {
        self.0.set(Some(act));
    }

    pub(super) fn call(self, thing: Thing) {
        let act = self.0.peek().clone();
        if let Some(act) = act {
            act(thing);
        }
    }
}

/// What somebody pressed on with the right button. It says so itself, before the message
/// hears of it.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Pointed(CopyValue<Option<Thing>>);

impl Pointed {
    /// The message is told about the same click right after this.
    pub(super) fn at(mut self, thing: Thing) {
        self.0.set(Some(thing));
    }
}

/// Everything that the menu of a message does, wherever it is opened.
#[derive(Clone)]
pub(super) struct Doing {
    pub(super) desk: Desk,
    talk: Talk,
    drafts: Drafts,
    host: Rc<dyn Host>,
    toasts: Toasts,
    texts: Texts,
    menu: Menu,
    pointed: Pointed,
    api: Signal<Option<veyvox_client::api::Api>>,
    transfers: Transfers,
    pub(super) windows: Windows,
    collector: Collector,
    line: Signal<Line>,
}

impl PartialEq for Doing {
    /// The rest is the same for the whole conversation.
    fn eq(&self, other: &Self) -> bool {
        self.menu == other.menu && self.pointed == other.pointed
    }
}

pub(super) fn use_doing() -> Doing {
    Doing {
        desk: use_desk(),
        talk: use_talk(),
        drafts: use_context(),
        host: use_host(),
        toasts: use_toasts(),
        texts: use_texts(),
        menu: use_menu(),
        pointed: use_context_provider(|| Pointed(CopyValue::new(None))),
        api: use_api(),
        transfers: use_transfers(),
        windows: use_windows(),
        collector: use_collector(),
        line: use_context(),
    }
}

/// A message, as far as its menu depends on it.
#[derive(Clone)]
pub(super) struct Subject {
    pub(super) message: Shared,
    /// Its text is nothing but this address, and only what is there is shown.
    pub(super) link: Option<String>,
    pub(super) row: Option<Rc<MountedData>>,
    pub(super) reacting: Signal<Option<At>>,
}

impl Doing {
    /// Shows a picture large, with the menu of its message.
    pub(super) fn enlarge(&self, owner: ScopeId, thing: Thing, subject: Subject) {
        let Thing {
            address,
            name,
            size,
            ..
        } = thing.clone();
        let (doing, copied) = (self.clone(), address.clone());
        let menu = self.clone();
        self.windows.open(Window::Picture(picture::Subject {
            address,
            name,
            size,
            owner,
            copy: Rc::new(move || doing.copy_picture(copied.clone())),
            menu: Rc::new(move || {
                let is_large = true;
                menu.items(Some(thing.clone()), subject.clone(), is_large)
            }),
        }));
    }

    /// Opens the menu under the mouse.
    pub(super) fn open_menu(&self, event: &MouseEvent, subject: Subject) {
        let mut pointed = self.pointed;
        let thing = pointed.0.take();
        let items = self.items(thing, subject, false);
        self.menu.open(event, items);
    }

    /// Opens the same menu below a button.
    pub(super) fn open_menu_at(&self, button: &Handle, subject: Subject) {
        let (doing, button) = (self.clone(), button.clone());
        self.desk.spawn(async move {
            // The button goes when the mouse leaves the message, and the menu stays. Fails only
            // if it is gone already.
            if let Ok(around) = measure::around(&button.0).await {
                doing
                    .menu
                    .show(At::Place(around), doing.items(None, subject, false));
            }
        });
    }

    /// Opens the menu of whoever wrote a message, if there is something to do with them: the
    /// message does not hear of the click then.
    pub(super) fn open_author_menu(&self, event: &MouseEvent, author: UserId) {
        let place = self.talk.place;
        let rights = *self.talk.rights.peek();
        let known = self.desk.known.peek();
        let Some(world) = known.as_ref() else {
            return;
        };
        if !rights.can_send || world.me().id == author {
            return;
        }

        let mut items = Vec::new();
        if let Some(name) = mentionable(world, place, author) {
            let (drafts, talk) = (self.drafts, self.talk);
            items.push(plain(format!("@{name}"), move || {
                drafts.mention(place, author);
                talk.call();
            }));
        }
        if rights.kind == Some(Kind::Channel) {
            let doing = self.clone();
            let poke = self.texts.get("chat:poke.action");
            items.push(plain(poke, move || doing.poke(author)));
        }
        drop(known);
        if !items.is_empty() {
            event.stop_propagation();
            self.menu.open(event, items);
        }
    }

    fn poke(&self, target_user_id: UserId) {
        if *self.line.peek() != Line::Up {
            let lost = self.texts.get("chat:poke.disconnected");
            return self.toasts.warn(lost);
        }
        self.desk.say(ClientEvent::ChannelPoke {
            channel_id: self.talk.place,
            target_user_id,
        });
    }

    /// Opens the menu of a sticker somebody reacted with.
    pub(super) fn open_sticker_menu(&self, event: &MouseEvent, address: &str) {
        // Its message is not what somebody pressed on, and there is nothing else to open.
        let items = self.of_thing(Thing::sticker(address), true);
        self.menu.open(event, items);
    }

    /// `is_large` if it is the menu of a picture that covers the conversation.
    fn items(&self, thing: Option<Thing>, subject: Subject, is_large: bool) -> Vec<Item> {
        let Subject {
            message,
            link,
            row,
            reacting,
        } = subject;
        let text = |key: &'static str| self.texts.get(key);
        let id = message.id;
        let place = message.place.channel_id;
        let rights = *self.talk.rights.peek();
        let about = self.about(&message);
        let is_sticker = Self::is_sticker(&message);
        let windows = self.windows;
        // Whatever goes on in the conversation has to be seen.
        let leave = move || {
            if is_large {
                windows.close();
            }
        };

        let mut items = Vec::new();
        if let Some(thing) = thing {
            items.extend(self.of_thing(thing, link.is_some()));
            items.push(Item::Line);
        }
        if let Some(link) = &link {
            items.extend(self.of_link(link));
            items.push(Item::Line);
        }
        if rights.can_react {
            items.push(self.quick_reactions(&message, row.clone(), reacting, leave));
            items.push(Item::Line);
        }
        if rights.can_send {
            let (doing, answered) = (self.clone(), message.clone());
            items.push(action(text("common:actions.reply"), REPLY, move || {
                leave();
                doing.reply_to(&answered);
            }));
        }
        if about.is_mine && !is_sticker {
            let editing = self.talk.editing;
            items.push(action(text("chat:menu.editMessage"), EDIT, move || {
                leave();
                let mut editing = editing;
                editing.set(Some(id));
            }));
        }
        let selected = row
            .filter(|_| !is_large)
            .and_then(|row| self.host.selected_text(&row));
        if let Some(selected) = selected.filter(|text| !text.is_empty()) {
            items.push(self.copies("chat:menu.copySelectedText", COPY_SELECTED, selected));
        }
        let content = message.content.clone().filter(|text| !text.is_empty());
        if let Some(content) = content.filter(|_| link.is_none() && !is_sticker) {
            items.push(self.copies("chat:menu.copyText", COPY_TEXT, content));
        }
        items.push(Item::Line);
        let desk = self.desk;
        if let Some(kind) = rights.kind {
            let doing = self.clone();
            let (name, shape) = if about.is_bookmarked {
                ("bookmarks:menu.remove", shapes::BOOKMARKED)
            } else {
                ("bookmarks:menu.add", shapes::BOOKMARK)
            };
            items.push(action(text(name), shape, move || {
                doing.bookmark(kind, id, !about.is_bookmarked);
            }));
        }
        if let Some(kind) = rights.kind.filter(|_| rights.can_pin()) {
            let name = if about.is_pinned {
                "chat:menu.unpinMessage"
            } else {
                "chat:menu.pinMessage"
            };
            let pinning = action(text(name), PIN, move || {
                pin(desk, (kind, place), id, !about.is_pinned);
            });
            items.push(pinning.crossed_if(about.is_pinned));
        }
        items.push(action(
            text("chat:menu.markUnread"),
            MARK_UNREAD,
            move || {
                desk.tell(|world| Some(world.mark_unread_from(place, id)));
            },
        ));
        if let Some(kind) = rights.kind.filter(|_| about.is_mine || rights.can_manage) {
            let delete = action(text("chat:menu.deleteMessage"), DELETE, move || {
                delete(desk, kind, id);
            });
            items.push(Item::Line);
            items.push(
                delete
                    .danger()
                    .asks(text("chat:message.actions.confirmDelete")),
            );
        }
        items
    }

    pub(super) fn reply_to(&self, message: &Shared) {
        let place = message.place.channel_id;
        self.drafts.reply_to(place, Some(message.clone()));
    }

    fn about(&self, message: &Shared) -> About {
        let known = self.desk.known.peek();
        known
            .as_ref()
            .map_or_default(|world| About::of(world, message))
    }

    /// Its text is not a text to read or to change.
    pub(super) fn is_sticker(message: &Shared) -> bool {
        let content = message.content.as_deref().unwrap_or_default();
        message.webhook_id.is_none() && sticker_address(content).is_some()
    }

    /// The address of a picture for anybody else.
    fn whole(&self, address: &str) -> String {
        let api = self.api.peek();
        match &*api {
            Some(api) if address.starts_with('/') => api.origin().at(address).into(),
            _ => address.to_owned(),
        }
    }

    fn of_thing(&self, thing: Thing, has_link: bool) -> Vec<Item> {
        let name = match thing.kind {
            ThingKind::Picture => "chat:menu.saveImage",
            ThingKind::Video => "chat:menu.saveVideo",
            ThingKind::Sound => "chat:menu.saveAudio",
            ThingKind::Other => return Vec::new(),
        };
        let (transfers, saved) = (self.transfers, thing.clone());
        let save = action(self.texts.get(name), SAVE, move || saved.save(&transfers));
        if thing.kind != ThingKind::Picture {
            return vec![save];
        }
        let keep = thing.can_be_kept.then(|| {
            let collector = &self.collector;
            collector
                .of_sticker(&thing.address)
                .or_else(|| collector.of_upload(&thing.address, &thing.name))
        });
        let address = thing.address;
        let mut items: Vec<Item> = keep.flatten().into_iter().collect();
        items.push(save);
        let (doing, copied) = (self.clone(), address.clone());
        items.push(action(
            self.texts.get("chat:menu.copyImage"),
            COPY_PICTURE,
            move || doing.copy_picture(copied.clone()),
        ));
        if !has_link {
            let (host, whole) = (self.host.clone(), self.whole(&address));
            items.push(action(
                self.texts.get("chat:menu.openOriginal"),
                OPEN,
                move || host.open_link(&whole),
            ));
        }
        items
    }

    /// Copies a picture, or its address if it moves or did not arrive.
    fn copy_picture(&self, address: String) {
        let doing = self.clone();
        self.desk.spawn(async move {
            let whole = doing.whole(&address);
            let (key, tone) = if moves(&address) {
                doing.host.copy(whole);
                ("chat:feedback.copiedGifLink", Tone::Success)
            } else if doing.host.copy_picture(&address).await {
                ("chat:feedback.copiedImage", Tone::Success)
            } else {
                doing.host.copy(whole);
                ("chat:feedback.copiedImageLink", Tone::Info)
            };
            doing.toasts.show(tone, doing.texts.get(key));
        });
    }

    fn of_link(&self, link: &str) -> [Item; 2] {
        let (doing, copied) = (self.clone(), link.to_owned());
        let (host, opened) = (self.host.clone(), link.to_owned());
        [
            action(self.texts.get("chat:menu.copyLink"), COPY_LINK, move || {
                doing.host.copy(copied.clone());
                let done = doing.texts.get("chat:menu.linkCopied");
                doing.toasts.show(Tone::Success, done);
            }),
            action(self.texts.get("chat:menu.openLink"), OPEN, move || {
                host.open_link(&opened);
            }),
        ]
    }

    fn copies(&self, name: &'static str, shape: &'static str, text: String) -> Item {
        let host = self.host.clone();
        action(self.texts.get(name), shape, move || host.copy(text.clone()))
    }

    fn quick_reactions(
        &self,
        message: &Shared,
        row: Option<Rc<MountedData>>,
        reacting: Signal<Option<At>>,
        leave: impl Fn() + Copy + 'static,
    ) -> Item {
        let (desk, talk, message) = (self.desk, self.talk, message.clone());
        let more = self.texts.get("common:actions.addReaction");
        Item::Own(Rc::new(move |close| {
            let mut reacting = reacting;
            let row = row.clone();
            rsx! {
                div { class: "flex items-center justify-between gap-1 px-1 py-0.5",
                    for emoji in QUICK_REACTIONS {
                        button {
                            key: "{emoji}",
                            r#type: "button",
                            class: "glass-pill w-9 h-9 flex items-center justify-center text-lg hover:bg-interactive-hover rounded-lg transition-colors touch:h-10 touch:w-10",
                            onclick: {
                                let message = message.clone();
                                move |event| {
                                    event.stop_propagation();
                                    toggle(desk, talk, &message, emoji.to_owned());
                                    close.call(());
                                }
                            },
                            {emoji}
                        }
                    }
                    button {
                        r#type: "button",
                        title: "{more}",
                        "aria-label": "{more}",
                        class: "glass-pill w-9 h-9 flex items-center justify-center text-txt-tertiary hover:text-txt-secondary hover:bg-interactive-hover rounded-lg transition-colors touch:h-10 touch:w-10",
                        onclick: move |event| {
                            event.stop_propagation();
                            let row = row.clone().map(|row| At::Element(Handle(row)));
                            close.call(());
                            leave();
                            reacting.set(row);
                        },
                        Icon { shape: ADD_REACTION, size: 18 }
                    }
                }
            }
        }))
    }

    /// Keeps a message among the bookmarks, or does not any more.
    pub(super) fn bookmark(&self, kind: Kind, id: MessageId, is_there: bool) {
        let Some(api) = self.api.peek().clone() else {
            return;
        };
        let (toasts, texts) = (self.toasts, self.texts);
        self.desk.spawn(async move {
            if let Err(failure) = api.bookmark(kind.bookmarks(), id, is_there).await {
                let key = if is_there {
                    "bookmarks:toast.addFailed"
                } else {
                    "bookmarks:toast.removeFailed"
                };
                toasts.warn(texts.fill(key, &[("reason", &texts.failure(&failure))]));
            }
        });
    }
}

/// Where a message stands with whoever looks at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct About {
    pub(super) is_mine: bool,
    pub(super) is_pinned: bool,
    pub(super) is_bookmarked: bool,
}

impl About {
    pub(super) fn of(world: &veyvox_client::world::World, message: &Shared) -> Self {
        let place = message.place.channel_id;
        Self {
            is_mine: message.user_id == AuthorId::Account(world.me().id),
            is_pinned: world.is_pinned(place, message.id),
            is_bookmarked: world.is_bookmarked(place, message.id),
        }
    }
}

impl Rights {
    /// Everybody may in a conversation of their own.
    pub(super) fn can_pin(self) -> bool {
        !self.is_over && (self.can_manage || self.kind == Some(Kind::Direct))
    }
}

/// Reacts, or takes the reaction back. What the message says now counts, not what it said
/// when a menu was opened.
pub(super) fn toggle(desk: Desk, talk: Talk, message: &Shared, emoji: String) {
    let rights = *talk.rights.peek();
    let id = message.id;
    let is_there = {
        let known = desk.known.peek();
        let Some(world) = known.as_ref() else {
            return;
        };
        let me = world.me().id;
        let history = world.history(talk.place);
        let now = history.and_then(|history| history.message(id));
        let mut reactions = now.unwrap_or(message).reactions.iter();
        reactions.any(|it| it.user_id == me && it.emoji == emoji)
    };
    if rights.is_over || (!is_there && !rights.can_react) {
        return;
    }
    desk.request(move |api| async move { api.react(id, &emoji, !is_there).await });
}

pub(super) fn pin(
    desk: Desk,
    (kind, place): (Kind, ConversationId),
    id: MessageId,
    is_there: bool,
) {
    desk.request(move |api| async move {
        if is_there {
            api.pin(kind, place, id).await
        } else {
            api.unpin(kind, place, id).await
        }
    });
}

pub(super) fn delete(desk: Desk, kind: Kind, id: MessageId) {
    desk.request(move |api| async move { api.delete_message(kind, id).await });
}

/// Whether a picture moves, which only its address keeps when it is copied.
fn moves(address: &str) -> bool {
    let path = address.split('?').next().unwrap_or_default();
    path.to_ascii_lowercase().ends_with(".gif") || super::row::is_moving_picture(address)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{Thing, moves};

    #[rstest]
    #[case("https://example.com/a/b.png?width=80", "b.png")]
    #[case("/api/uploads/a.webp", "a.webp")]
    #[case("https://example.com/", "image")]
    fn a_picture_is_saved_under_the_name_in_its_address(#[case] address: &str, #[case] name: &str) {
        assert_eq!(Thing::picture(address).name, name);
    }

    #[rstest]
    #[case("/api/uploads/a.GIF?width=80", true)]
    #[case("https://media.tenor.com/a/b", true)]
    #[case("/api/uploads/a.png", false)]
    #[case("https://example.com/gif", false)]
    fn a_moving_picture_is_copied_as_its_address(#[case] address: &str, #[case] is_so: bool) {
        assert_eq!(moves(address), is_so);
    }
}
