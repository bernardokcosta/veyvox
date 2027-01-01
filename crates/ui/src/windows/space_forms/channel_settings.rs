use dioxus::prelude::*;
use veyvox_client::api::Scope;
use veyvox_domain::{
    ids::{CategoryId, ConversationId, SpaceId},
    permissions::Permissions,
};
use veyvox_protocol::{
    ChannelKind,
    channels::{BITRATES, EditChannel},
};

use super::{
    overview::{Kind, Look, Overview, Reply},
    pages::{Named, Page, groups},
    webhooks::Webhooks,
};
use crate::{
    account::{use_api, use_view},
    layers::{Confirm, Danger},
    parts::shapes::LOCK,
    texts::use_texts,
    windows::{
        SettingsFrame,
        permissions::{Followed, OverridesEditor, TEXT_CHANNEL, VOICE_CHANNEL, use_overrides},
        space_parts::{Failed, PageTitle, Rich},
        use_windows,
    },
};

/// What the window shows of a channel.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a right or a sign of its own, and any of them can be there"
)]
struct Shown {
    name: String,
    is_voice: bool,
    topic: Option<String>,
    bitrate: i64,
    category: Option<(CategoryId, String)>,
    /// Where nobody can speak, whatever its permissions say.
    is_for_the_absent: bool,
    can_manage: bool,
    can_share: bool,
    can_hook: bool,
    can_write: bool,
}

fn use_shown(space: SpaceId, channel: ConversationId) -> Option<Shown> {
    use_view(move |world| {
        let space = world.space(space)?;
        let channel = space.channels.get(&channel)?;
        let category = channel.category_id.and_then(|id| space.categories.get(&id));
        let here = channel.my_permissions.unwrap_or_default();
        let is_voice = channel.kind == ChannelKind::Voice;
        Some(Shown {
            name: channel.name.clone(),
            is_voice,
            topic: channel.topic.clone(),
            bitrate: channel.voice_bitrate_kbps.unwrap_or(BITRATES[0]),
            category: category.map(|category| (category.id, category.name.clone())),
            is_for_the_absent: space.space.afk_channel_id == Some(channel.id),
            can_manage: here.contains(Permissions::MANAGE_CHANNELS),
            can_share: space.my_permissions.contains(Permissions::MANAGE_ROLES),
            can_hook: !is_voice && here.contains(Permissions::MANAGE_WEBHOOKS),
            can_write: here.contains(Permissions::SEND_MESSAGES),
        })
    })
    .flatten()
}

/// The settings of a channel.
#[component]
pub(in super::super) fn ChannelSettings(space: SpaceId, channel: ConversationId) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let api = use_api();
    let mut open = use_signal(Page::default);
    let mut is_asking = use_signal(|| false);
    let mut is_deleting = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    let shown = use_shown(space, channel);
    let state = use_memo(use_reactive!(|shown| shown));
    let overrides = use_overrides(move || {
        let can_share = state.read().as_ref()?.can_share;
        can_share.then_some(Scope::Channel(channel))
    });
    let of_category = use_overrides(move || {
        let state = state.read();
        let shown = state.as_ref().filter(|shown| shown.can_share)?;
        Some(Scope::Category(shown.category.as_ref()?.0))
    });
    // It was deleted, or is hidden from them now.
    use_effect(move || {
        if state.read().is_none() {
            windows.close();
        }
    });
    let save = use_callback(move |(change, done): (EditChannel, Reply)| {
        let Some(api) = api.peek().clone() else {
            return;
        };
        spawn(async move {
            let answer = api.change_channel(channel, &change).await;
            done.call(answer.map(|_| ()));
        });
    });
    let delete = move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_deleting()) else {
            return;
        };
        is_deleting.set(true);
        problem.set(None);
        spawn(async move {
            match api.delete_channel(channel).await {
                Ok(()) => windows.close(),
                Err(failure) => {
                    problem.set(Some(texts.failure(&failure)));
                    is_asking.set(false);
                }
            }
            is_deleting.set(false);
        });
    };
    let mut pages = vec![Page::Overview];
    if let Some(shown) = &shown {
        pages.extend(shown.can_share.then_some(Page::Permissions));
        pages.extend(shown.can_hook.then_some(Page::Webhooks));
    }
    // What somebody was looking at can be taken from them.
    let is_there = pages.contains(&open());
    use_effect(use_reactive!(|is_there| if !is_there {
        open.set(Page::Overview);
    }));
    let Some(shown) = shown else {
        return rsx! {};
    };

    let kind = if shown.is_voice {
        Kind::Voice
    } else {
        Kind::Text
    };
    let is_private = overrides.is_private(space);
    let about = shown.category.as_ref().map(|(_, name)| name.clone());
    let about = about.unwrap_or_else(|| texts.get("spaces:channel.settings.channelLabel"));
    let page = if is_there { open() } else { Page::Overview };
    let named = [("name", &shown.name as &dyn std::fmt::Display)];
    rsx! {
        SettingsFrame {
            card: rsx! {
                Named {
                    shape: if is_private { LOCK } else { kind.shape() },
                    name: shown.name.clone(),
                    about,
                }
            },
            groups: groups(&pages, texts),
            open,
            onclose: move |()| windows.close(),
            div { class: "settings-page",
                match page {
                    Page::Overview => rsx! {
                        Overview {
                            kind,
                            saved: Look {
                                name: shown.name.clone(),
                                topic: shown.topic.clone(),
                                bitrate: shown.is_voice.then_some(shown.bitrate),
                            },
                            can_manage: shown.can_manage,
                            can_share: shown.can_share,
                            space,
                            overrides,
                            onsave: save,
                            ondelete: move |()| is_asking.set(true),
                        }
                        if let Some(problem) = problem() {
                            div { class: "mt-5", Failed { text: problem } }
                        }
                    },
                    Page::Permissions => rsx! {
                        div { class: "space-y-5",
                            PageTitle { text: texts.get("spaces:permissions.title") }
                            OverridesEditor {
                                space,
                                overrides,
                                bits: if shown.is_voice { VOICE_CHANNEL } else { TEXT_CHANNEL },
                                forced: if shown.is_for_the_absent { Permissions::SPEAK } else { Permissions::empty() },
                                unhide_note: texts.get("spaces:channel.settings.private.unhideOnSave"),
                                category: shown
                                    .category
                                    .clone()
                                    .map(|(_, name)| Followed {
                                        name,
                                        overrides: of_category,
                                    }),
                            }
                        }
                    },
                    Page::Webhooks => rsx! {
                        Webhooks { channel, can_issue: shown.can_write }
                    },
                }
            }
        }
        if is_asking() {
            Confirm {
                title: texts.fill("spaces:channel.delete.title", &named),
                label: texts.get("spaces:channel.delete.confirm"),
                danger: Danger::High,
                is_busy: is_deleting(),
                onconfirm: delete,
                onclose: move |()| is_asking.set(false),
                Rich { pieces: texts.pieces(kind.warning(), &named) }
            }
        }
    }
}
