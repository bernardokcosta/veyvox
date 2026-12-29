//! What another app handed over, to send it from here: somebody chooses where, and finds it
//! in the field there.

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::ChannelKind;

use super::{Rights, attach::Attach, drafts::Drafts};
use crate::{
    account::{Known, use_view},
    frame::rail::Pictures,
    layers::Dialog,
    parts::{Avatar, Face, Family},
    place::{place_of, use_place},
    system::Handed,
    texts::{Texts, use_texts},
    transfers::use_transfers,
    windows::{Window, use_windows},
    wording::{conversation_name, others},
};

/// What has no place yet. It waits until somebody is signed in.
#[derive(Clone, Copy)]
pub(crate) struct InHand(pub(crate) Signal<Option<Handed>>);

/// Asks where it shall go, for as long as somebody is signed in.
pub(crate) fn use_handed() {
    let InHand(handed) = use_context();
    let windows = use_windows();
    let is_there = use_memo(move || handed.read().is_some());
    use_effect(move || {
        if is_there() {
            windows.open(Window::SendTo);
        }
    });
}

/// Where something can go.
#[derive(Debug, Clone, PartialEq)]
struct Target {
    id: ConversationId,
    name: String,
    look: Look,
}

#[derive(Debug, Clone, PartialEq)]
enum Look {
    Talk {
        faces: Vec<Face>,
        icon: Option<String>,
        is_group: bool,
    },
    Channel {
        space: String,
        space_id: String,
        icon: Option<String>,
        color: Option<String>,
    },
}

/// The conversations that fit what was written, the last one first, and then the channels, by
/// their name or that of their space.
fn targets(world: &World, written: &str, has_files: bool, texts: Texts) -> Vec<Target> {
    let wanted = written.trim().to_lowercase();
    let fits = |name: &str| name.to_lowercase().contains(&wanted);
    let is_open = |id| {
        let rights = Rights::of(world, id);
        rights.can_send && (rights.can_attach || !has_files)
    };

    let talks = world.conversations(None).into_iter();
    let talks = talks
        .filter(|it| is_open(it.id))
        .map(|conversation| Target {
            id: conversation.id,
            name: conversation_name(world, conversation, texts),
            look: Look::Talk {
                faces: Face::of(world, others(world, conversation)),
                icon: conversation.icon.clone(),
                is_group: conversation.owner_id.is_some(),
            },
        });
    let channels = world.spaces().flat_map(|joined| {
        let sections = joined.sections().into_iter();
        let channels = sections.flat_map(|section| section.channels);
        channels
            .filter(|it| it.kind == ChannelKind::Text && is_open(it.id))
            .map(|channel| Target {
                id: channel.id,
                name: channel.name.clone(),
                look: Look::Channel {
                    space: joined.space.name.clone(),
                    space_id: joined.space.id.to_string(),
                    icon: joined.space.icon.clone(),
                    color: joined.space.avatar_color.clone(),
                },
            })
    });
    talks
        .filter(|it| fits(&it.name))
        .chain(channels.filter(|it| {
            fits(&it.name) || matches!(&it.look, Look::Channel { space, .. } if fits(space))
        }))
        .collect()
}

/// Chooses where it goes.
#[component]
pub(crate) fn SendTo() -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let InHand(mut handed) = use_context();
    let known: Known = use_context();
    let drafts: Drafts = use_context();
    let transfers = use_transfers();
    let mut place = use_place();
    let mut written = use_signal(String::new);
    let found = use_view(move |world| {
        let has_files = handed
            .read()
            .as_ref()
            .is_some_and(|it| !it.files.is_empty());
        targets(world, &written.read(), has_files, texts)
    })
    .unwrap_or_default();

    let send = move |id: ConversationId| {
        let Some(Handed { text, files }) = handed.take() else {
            return;
        };
        let there = known.peek().as_ref().and_then(|world| place_of(world, id));
        let Some(there) = there else {
            return;
        };
        if !text.is_empty() {
            drafts.add(id, &text);
        }
        Attach {
            place: id,
            drafts,
            transfers,
        }
        .add(files);
        windows.close();
        place.set(there);
    };
    rsx! {
        Dialog {
            title: texts.get("native:handed.title"),
            onclose: move |()| {
                handed.set(None);
                windows.close();
            },
            div { class: "space-y-3",
                input {
                    r#type: "text",
                    class: "input-search w-full py-2 text-[14px]",
                    placeholder: texts.get("common:actions.search"),
                    "aria-label": texts.get("common:actions.search"),
                    value: "{written}",
                    oninput: move |event| written.set(event.value()),
                }
                div { class: "max-h-[50vh] overflow-y-auto space-y-[2px]",
                    if found.is_empty() {
                        div { class: "py-4 text-center text-txt-tertiary text-[14px]",
                            {texts.get("dm:search.noResults")}
                        }
                    }
                    for target in found {
                        Row {
                            key: "{target.id}",
                            target,
                            onpick: move |id| {
                                let mut send = send;
                                send(id);
                            },
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Row(target: Target, onpick: Callback<ConversationId>) -> Element {
    let id = target.id;
    let (name, space) = match &target.look {
        Look::Talk { .. } => (target.name, None),
        Look::Channel { space, .. } => (format!("# {}", target.name), Some(space.clone())),
    };
    rsx! {
        button {
            r#type: "button",
            class: "w-full flex items-center gap-3 px-3 py-2 rounded-[4px] hover:bg-interactive-hover transition-colors text-left touch:min-h-10",
            onclick: move |_| onpick.call(id),
            match target.look {
                Look::Talk { faces, icon, is_group } => rsx! {
                    Pictures { faces, is_group, icon, size: 36 }
                },
                Look::Channel { space, space_id, icon, color } => rsx! {
                    Avatar {
                        picture: icon,
                        name: space,
                        id: space_id,
                        color,
                        size: 36,
                        family: Family::Space,
                    }
                },
            }
            div { class: "flex-1 min-w-0",
                div { class: "text-[14px] font-medium text-txt-primary truncate", {name} }
                if let Some(space) = space {
                    div { class: "text-[12px] text-txt-tertiary truncate", {space} }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::{Value, json};
    use veyvox_client::world::fixtures::{GENERAL, TALK, VOICE, channel, hear, with, world};
    use veyvox_domain::permissions::Permissions;
    use veyvox_locale::{Catalog, Language};

    use super::*;

    const RULES: ConversationId = ConversationId::new(22);
    const LINKS: ConversationId = ConversationId::new(23);

    fn may(id: ConversationId, bits: Permissions) -> Value {
        let position = i64::try_from(id.get()).unwrap();
        let channel = channel(id, "text", position, None);
        let bits = bits.bits().to_string();
        json!({
            "type": "channel_created", "spaceId": "10",
            "channel": with(channel, json!({ "myPermissions": bits })),
        })
    }

    /// In one channel somebody only reads, in one they only write, and in one they do all.
    fn known() -> World {
        let read = Permissions::VIEW_CHANNEL;
        let write = read | Permissions::SEND_MESSAGES;
        let mut world = world();
        hear(&mut world, may(RULES, read));
        hear(&mut world, may(LINKS, write));
        hear(&mut world, may(GENERAL, write | Permissions::ATTACH_FILES));
        world
    }

    fn found(written: &str, has_files: bool) -> Vec<ConversationId> {
        let dom = VirtualDom::new(|| rsx! {});
        let targets = dom.in_scope(ScopeId::ROOT, || {
            let texts = Texts(Signal::new(Catalog::load(Language::En)));
            targets(&known(), written, has_files, texts)
        });
        targets.into_iter().map(|it| it.id).collect()
    }

    #[rstest]
    #[case(false, &[TALK, GENERAL, LINKS])]
    #[case(true, &[TALK, GENERAL])]
    fn only_places_that_take_it_are_offered(
        #[case] has_files: bool,
        #[case] expected: &[ConversationId],
    ) {
        assert_eq!(found("", has_files), expected);
    }

    #[test]
    fn a_channel_is_found_by_the_name_of_its_space() {
        assert_eq!(found(" tEAm", false), [GENERAL, LINKS]);
        assert!(!found("", false).contains(&VOICE));
    }

    #[test]
    fn nothing_fits_what_nobody_is_called() {
        assert!(found("nowhere", false).is_empty());
    }
}
