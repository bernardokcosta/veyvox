use dioxus::prelude::*;
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_locale::DateStyle;
use veyvox_protocol::spaces::Ban;

use crate::{
    account::use_api,
    parts::Avatar,
    texts::{Texts, use_texts},
    windows::space_parts::{Failed, PageTitle, SmallTitle},
};

/// Who may not come back.
#[component]
pub(super) fn Bans(space: SpaceId) -> Element {
    let texts = use_texts();
    let api = use_api();
    let mut bans = use_signal(|| None::<Vec<Ban>>);
    let mut problem = use_signal(|| None::<String>);
    use_future(move || async move {
        let Some(api) = api.peek().clone() else {
            return;
        };
        match api.bans(space).await {
            Ok(all) => bans.set(Some(all)),
            Err(failure) => {
                problem.set(Some(texts.failure(&failure)));
                bans.set(Some(Vec::new()));
            }
        }
    });
    let unban = use_callback(move |id: UserId| {
        let Some(api) = api.peek().clone() else {
            return;
        };
        problem.set(None);
        spawn(async move {
            match api.unban(space, id).await {
                Ok(()) => {
                    if let Some(all) = &mut *bans.write() {
                        all.retain(|ban| ban.user_id != id);
                    }
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
        });
    });
    let Some(all) = bans() else {
        return rsx! {
            div { class: "flex items-center justify-center py-8",
                div { class: "text-txt-tertiary text-sm", {texts.get("spaces:bans.loading")} }
            }
        };
    };
    let total = texts.number(all.len() as u64);
    rsx! {
        div { class: "space-y-4",
            div { class: "mb-6",
                PageTitle { text: texts.get("spaces:bans.title") }
            }
            if let Some(problem) = problem() {
                Failed { text: problem }
            }
            p { class: "text-xs text-txt-tertiary", {texts.get("spaces:bans.description")} }
            if all.is_empty() {
                div { class: "text-center py-8 text-txt-tertiary text-sm", {texts.get("spaces:bans.empty")} }
            } else {
                div {
                    SmallTitle { text: texts.fill("spaces:bans.listHeading", &[("total", &total)]) }
                    div { class: "rounded-lg bg-tint/[0.02] p-2",
                        div { class: "space-y-0.5",
                            for ban in all {
                                BanRow { key: "{ban.user_id}", onunban: move |()| unban.call(ban.user_id), ban }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Who banned somebody, when, and why.
fn explained(ban: &Ban, texts: Texts) -> String {
    let moderator = match (&ban.moderator, ban.banned_by) {
        (Some(moderator), _) => moderator.shown_name().to_owned(),
        (None, Some(id)) => id.to_string(),
        (None, None) => texts.get("common:states.unknown"),
    };
    let date = texts.date(ban.created_at, DateStyle::Numeric);
    let mut named: Vec<(&str, &dyn std::fmt::Display)> =
        vec![("moderator", &moderator), ("date", &date)];
    let Some(reason) = ban.reason.as_ref().filter(|reason| !reason.is_empty()) else {
        return texts.fill("spaces:bans.bannedBy", &named);
    };
    named.push(("reason", reason));
    texts.fill("spaces:bans.bannedByWithReason", &named)
}

#[component]
fn BanRow(ban: Ban, onunban: Callback<()>) -> Element {
    let texts = use_texts();
    let user = ban.user.as_ref();
    let name = user.map_or_else(
        || ban.user_id.to_string(),
        |user| user.shown_name().to_owned(),
    );
    rsx! {
        div { class: "flex items-center justify-between p-2 rounded hover:bg-interactive-hover transition-colors",
            div { class: "flex items-center gap-2 min-w-0",
                Avatar {
                    picture: user.and_then(|user| user.avatar.clone()),
                    name: name.clone(),
                    id: "{ban.user_id}",
                    color: user.and_then(|user| user.avatar_color.clone()),
                    size: 32,
                }
                div { class: "min-w-0",
                    div { class: "text-sm font-medium truncate", {name} }
                    div { class: "text-[11px] text-txt-tertiary truncate", {explained(&ban, texts)} }
                }
            }
            button {
                r#type: "button",
                class: "px-2 py-1 text-xs text-txt-secondary hover:text-txt-primary hover:bg-surface-base rounded transition-colors flex-shrink-0 touch:min-h-10",
                onclick: move |_| onunban.call(()),
                {texts.get("spaces:bans.unban")}
            }
        }
    }
}
