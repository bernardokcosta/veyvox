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
    overview::Overview,
    pages::{Page, Pages},
    topic::Topic,
    voice_quality::VoiceQuality,
    webhooks::Webhooks,
};
use crate::{
    account::{use_api, use_view},
    layers::{Confirm, Danger},
    parts::shapes::{CHANNEL, VOICE},
    texts::use_texts,
    windows::{
        permissions::{Followed, OverridesEditor, TEXT_CHANNEL, VOICE_CHANNEL, use_overrides},
        space_parts::{Reply, Rich},
        use_windows,
    },
};

/// The name of a channel as the server keeps it.
fn normal_name(written: &str) -> String {
    let words: Vec<_> = written.split_whitespace().collect();
    words.join("-").to_lowercase()
}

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
    let mut wanted = use_signal(|| Page::Overview);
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
        problem.set(None);
        spawn(async move {
            let answer = api.change_channel(channel, &change).await;
            if let Err(failure) = &answer {
                problem.set(Some(texts.failure(failure)));
            }
            done.call(answer.map(|_| ()));
        });
    });
    let delete = move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_deleting()) else {
            return;
        };
        is_deleting.set(true);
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
    let Some(shown) = shown else {
        return rsx! {};
    };

    let overview = texts.get("spaces:settings.nav.tabs.overview");
    let mut pages = vec![(Page::Overview, overview)];
    if shown.can_share {
        pages.push((Page::Permissions, texts.get("spaces:permissions.title")));
    }
    if shown.can_hook {
        pages.push((Page::Webhooks, texts.get("spaces:webhooks.title")));
    }
    // What somebody was looking at can be taken from them.
    let is_there = pages.iter().any(|(page, _)| *page == wanted());
    let open = if is_there { wanted() } else { Page::Overview };
    let warning = if shown.is_voice {
        "spaces:channel.delete.descriptionVoice"
    } else {
        "spaces:channel.delete.description"
    };
    let named = [("name", &shown.name as &dyn std::fmt::Display)];
    rsx! {
        Pages {
            title: texts.get("spaces:channel.settings.title"),
            pages,
            open,
            onopen: move |page| wanted.set(page),
            match open {
                Page::Overview => rsx! {
                    Overview {
                        texts_in: "spaces:channel.settings",
                        label: texts.get("spaces:channel.settings.channelLabel"),
                        name: shown.name.clone(),
                        icon: if shown.is_voice { VOICE } else { CHANNEL },
                        normal: move |written: String| normal_name(&written),
                        can_manage: shown.can_manage,
                        can_share: shown.can_share,
                        space,
                        overrides,
                        problem,
                        onrename: move |(name, done)| {
                            let change = EditChannel { name: Some(name), ..EditChannel::default() };
                            save.call((change, done));
                        },
                        ondelete: move |()| is_asking.set(true),
                        if shown.is_voice {
                            VoiceQuality {
                                value: shown.bitrate,
                                can_edit: shown.can_manage,
                                onsave: move |(bitrate, done)| {
                                    let change = EditChannel {
                                        voice_bitrate_kbps: Some(bitrate),
                                        ..EditChannel::default()
                                    };
                                    save.call((change, done));
                                },
                            }
                        } else {
                            Topic {
                                topic: shown.topic.clone(),
                                can_edit: shown.can_manage,
                                onsave: move |(topic, done): (Option<String>, Reply)| {
                                    let change = EditChannel { topic: topic.into(), ..EditChannel::default() };
                                    save.call((change, done));
                                },
                            }
                        }
                    }
                },
                Page::Permissions => rsx! {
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
                },
                Page::Webhooks => rsx! {
                    Webhooks { channel, can_issue: shown.can_write }
                },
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
                Rich { pieces: texts.pieces(warning, &named) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("  General  Talk ", "general-talk")]
    #[case("news", "news")]
    #[case(" \t ", "")]
    fn a_name_is_shown_as_the_server_keeps_it(#[case] written: &str, #[case] name: &str) {
        assert_eq!(normal_name(written), name);
    }
}
