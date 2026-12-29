use dioxus::prelude::*;
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_protocol::bots::BotSpace;

use super::{BUTTON, DANGER, use_workshop};
use crate::texts::use_texts;

/// The spaces a bot is in or can be added to.
#[component]
pub(super) fn Spaces(
    bot: UserId,
    /// The server did not say them.
    onfail: Callback<()>,
) -> Element {
    let texts = use_texts();
    let workshop = use_workshop();
    let is_busy = (workshop.is_busy)();
    let mut spaces = use_signal(|| None::<Vec<BotSpace>>);
    use_future(move || async move {
        let ask = workshop.ask(|api| async move { api.bot_spaces(bot).await });
        match ask.await {
            Some(known) => spaces.set(Some(known)),
            None => onfail.call(()),
        }
    });
    let set = move |space: SpaceId, is_member: bool| async move {
        let ask = workshop.ask(|api| async move {
            if is_member {
                api.add_bot(bot, space, None).await
            } else {
                api.remove_bot(bot, space).await
            }
        });
        if ask.await.is_some()
            && let Some(spaces) = &mut *spaces.write()
            && let Some(known) = spaces.iter_mut().find(|known| known.id == space)
        {
            known.bot_is_member = is_member;
        }
    };
    let note = match &*spaces.read() {
        None => Some("settings:bots.spaces.loading"),
        Some(spaces) if spaces.is_empty() => Some("settings:bots.spaces.empty"),
        Some(_) => None,
    };
    let known = spaces.read().clone().unwrap_or_default();
    rsx! {
        div { class: "rounded-md bg-surface-input p-2.5 space-y-1.5",
            div { class: "text-xs font-semibold text-txt-tertiary", {texts.get("settings:bots.spaces.title")} }
            if let Some(note) = note {
                div { class: "text-xs text-txt-tertiary", {texts.get(note)} }
            }
            for space in known {
                div {
                    key: "{space.id}",
                    class: "flex flex-wrap items-center justify-between gap-2",
                    span { class: "min-w-0 flex-1 text-sm text-txt-primary truncate", {space.name} }
                    if space.bot_is_member {
                        div { class: "flex items-center gap-2 shrink-0",
                            span { class: "text-xs text-txt-tertiary",
                                {texts.get("settings:bots.spaces.added")}
                            }
                            button {
                                r#type: "button",
                                class: DANGER,
                                disabled: is_busy,
                                onclick: move |_| set(space.id, false),
                                {texts.get("settings:bots.spaces.remove")}
                            }
                        }
                    } else {
                        button {
                            r#type: "button",
                            class: "{BUTTON} shrink-0",
                            disabled: is_busy,
                            onclick: move |_| set(space.id, true),
                            {texts.get("settings:bots.spaces.add")}
                        }
                    }
                }
            }
        }
    }
}
