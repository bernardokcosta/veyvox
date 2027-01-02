//! A conversation: its messages, and the field to write in.

mod attach;
mod code;
mod commands;
mod composer;
mod draft;
mod drafts;
mod files;
mod handed;
mod lines;
mod list;
mod mentions;
mod menu;
mod people;
mod pins;
mod poke;
mod positions;
mod previews;
mod reactions;
mod rich;
mod row;
mod search;
mod space_invite;
mod system;
mod typing;
mod welcome;
mod whisper;

use dioxus::prelude::*;
use veyvox_client::{api::Kind, world::World};
use veyvox_domain::{
    ids::{ConversationId, MessageId},
    permissions::Permissions,
};

pub(crate) use self::drafts::adopted_drafts;
use self::{
    attach::{DropHint, use_attach},
    composer::Composer,
    list::{List, Lister},
    search::SearchButton,
};
pub(crate) use self::{
    drafts::use_kept_drafts,
    handed::{InHand, SendTo, use_handed},
    people::{
        Mentioned, OWNER, author, color, mentioned_person, mentioned_role, owner_color, space_of,
    },
    pins::Pins,
    poke::{Poke, Pokes},
    positions::use_positions_provider,
    previews::card_text,
    rich::Link,
};
use crate::{
    account::{Known, use_view},
    desk::use_desk,
    frame::RightToggle,
    layers::{use_held, use_layers},
    layout::use_layout,
    parts::{HeaderButton, shapes},
    people::use_people,
    texts::use_texts,
    transfers::TransfersButton,
    windows::{Window, use_windows},
};

/// What somebody may do in a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(clippy::struct_excessive_bools, reason = "each is a right of its own")]
struct Rights {
    kind: Option<Kind>,
    can_read: bool,
    can_send: bool,
    can_attach: bool,
    can_react: bool,
    can_manage: bool,
    /// To mention everyone, and every role.
    can_mention_all: bool,
    /// A direct conversation with somebody who deleted their account.
    is_over: bool,
}

impl Rights {
    fn of(world: &World, place: ConversationId) -> Self {
        let kind = world.kind(place);
        if let Some((space, channel)) = world.channel(place) {
            let held = channel.my_permissions.unwrap_or(space.my_permissions);
            return Self {
                kind,
                can_read: held.contains(Permissions::READ_MESSAGE_HISTORY),
                can_send: held.contains(Permissions::SEND_MESSAGES),
                can_attach: held.contains(Permissions::ATTACH_FILES),
                can_react: held.contains(Permissions::ADD_REACTIONS),
                can_manage: held.contains(Permissions::MANAGE_MESSAGES),
                can_mention_all: held.contains(Permissions::MENTION_EVERYONE),
                is_over: false,
            };
        }
        let Some(conversation) = world.conversation(place) else {
            return Self::default();
        };
        let me = world.me().id;
        let mut others = conversation.members.iter().filter(|id| **id != me);
        let is_over = conversation.owner_id.is_none()
            && others
                .next()
                .and_then(|id| world.person(*id))
                .is_some_and(|partner| partner.is_deleted);
        Self {
            kind,
            can_read: true,
            can_send: !is_over,
            can_attach: !is_over,
            can_react: !is_over,
            can_manage: false,
            can_mention_all: false,
            is_over,
        }
    }
}

/// The conversation that is open, for everything in it.
#[derive(Clone, Copy, PartialEq)]
struct Talk {
    place: ConversationId,
    rights: Memo<Rights>,
    /// The own message that is being changed.
    editing: Signal<Option<MessageId>>,
    /// How often something was written into the field from elsewhere, after which it is to
    /// have the focus.
    called: Signal<u32>,
}

impl Talk {
    /// Lets somebody go on with what was written into the field from elsewhere.
    fn call(mut self) {
        self.called += 1;
    }
}

fn use_talk() -> Talk {
    use_context()
}

/// Goes to a message of the open conversation.
#[derive(Clone, Copy, PartialEq)]
struct Jump(Signal<Option<MessageId>>);

impl Jump {
    fn to(mut self, id: MessageId) {
        self.0.set(Some(id));
    }
}

/// The header of a conversation, which says `title`. `tools` are the first buttons at the
/// right.
#[component]
pub(crate) fn TalkHeader(title: Element, tools: Element) -> Element {
    rsx! {
        div { class: "h-12 px-5 flex items-center justify-between border-b border-border-hard flex-shrink-0 z-10 bg-surface-chat",
            div { class: "flex items-center gap-[10px] min-w-0 flex-1", {title} }
            div { class: "flex items-center gap-1 flex-shrink-0",
                {tools}
                Pins {}
                SearchButton {}
                BookmarksButton {}
                TransfersButton {}
                RightToggle { has_line: true }
            }
        }
    }
}

/// A conversation below its header, which is what is given to it. `placeholder` is what the
/// empty field says. Has to have the place as its key.
#[component]
pub(crate) fn Conversation(
    place: ConversationId,
    placeholder: String,
    children: Element,
) -> Element {
    let known = use_context::<Known>();
    let rights = use_memo(move || {
        let known = known.read();
        known
            .as_ref()
            .map_or_default(|world| Rights::of(world, place))
    });
    let talk = use_context_provider(|| Talk {
        place,
        rights,
        editing: Signal::new(None),
        called: Signal::new(0),
    });
    let desk = use_desk();
    use_context_provider(|| Lister::new(desk, place));
    let jump = use_context_provider(|| Jump(Signal::new(None)));
    let people = use_people();
    use_effect(move || {
        // Somebody came for a message, from another place or from a window over this one.
        if let Some(message) = people.take_goal(place) {
            jump.to(message);
        }
    });
    let clearance = use_signal(|| 68.0_f64);
    let typing = use_signal(|| 0.0_f64);
    let (layout, layers) = (use_layout(), use_layers());
    let below = composer::below(layout, layers.size().height);
    let held = use_held();
    let attach = use_attach();
    let can_drop = use_memo(move || {
        let rights = rights.read();
        rights.can_send && rights.can_attach
    });
    use_effect(move || {
        // Only for what is known: a place can be opened before its space is there.
        if talk.rights.read().kind.is_some() {
            desk.change(|world| world.look_at_kept(place));
        }
    });

    rsx! {
        {children}
        div {
            class: "flex-1 min-h-0 flex flex-col relative",
            style: "--composer-clearance:calc({clearance() + typing()}px + {below})",
            ondragenter: move |event| {
                if can_drop() {
                    held.enter(&event);
                }
            },
            ondragover: move |event| {
                if can_drop() {
                    held.over(&event);
                }
            },
            ondragleave: move |_| held.leave(),
            ondrop: move |event| {
                if can_drop() {
                    attach.add(held.drop(&event));
                }
            },
            if held.is_over() {
                DropHint {}
            }
            List {}
            if talk.rights.read().is_over {
                Over {}
            } else {
                Composer { placeholder, clearance, typing }
            }
        }
    }
}

/// Opens the bookmarks of the account.
#[component]
fn BookmarksButton() -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let is_open = use_memo(move || windows.is_open(&Window::Bookmarks));
    rsx! {
        HeaderButton {
            shape: shapes::BOOKMARK,
            size: 20,
            name: texts.get("bookmarks:title"),
            is_open: is_open(),
            onclick: move |()| windows.open(Window::Bookmarks),
        }
    }
}

/// Instead of the field to write in, when nobody would read it.
#[component]
fn Over() -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "px-4 pb-4 pt-1",
            div { class: "glass-bubble flex items-center gap-2 px-4 py-3 rounded-[14px] text-txt-tertiary text-[14px] justify-center select-none",
                svg {
                    width: "16",
                    height: "16",
                    view_box: "0 0 24 24",
                    fill: "currentColor",
                    class: "opacity-70 flex-shrink-0",
                    path { d: "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm1 15h-2v-2h2v2zm0-4h-2V7h2v6z" }
                }
                span { {texts.get("dm:deletedNotice.accountDeleted")} }
            }
        }
    }
}

/// The part of the world that a component of a conversation shows. What it shows does not
/// change its identity: the conversation has a key.
fn use_part<T: Clone + PartialEq + 'static>(
    mut view: impl FnMut(&World, ConversationId) -> T + 'static,
) -> Option<T> {
    let talk = use_talk();
    use_view(move |world| view(world, talk.place))
}
