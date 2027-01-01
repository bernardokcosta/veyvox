use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::{NoInvite, read_invite, time::sleep};
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::{ErrorCode, Visibility, spaces::InvitePreview};

use super::{
    enter::use_enter,
    entry::{Asked, Entry, MESSAGE_MOST, ask, enter},
};
use crate::{
    account::use_api,
    parts::{Avatar, Family, Spinner},
    texts::use_texts,
    windows::{
        space_parts::{Area, ColorStrip, Field, Pane, SmallTitle, SpaceCard},
        use_windows,
    },
};

/// How long a link can be that somebody pastes.
const LINK_MOST: usize = 500;

/// The server is not asked about an invite before somebody stops writing for this long.
const PAUSE: Duration = Duration::from_millis(400);

/// Where the invite leads that is written.
#[derive(Debug, Clone, PartialEq)]
enum Found {
    Nothing,
    /// It is being looked for.
    Looking,
    Space(InvitePreview),
    /// Nowhere, and why.
    Wrong(String),
}

impl Found {
    const fn space(&self) -> Option<&InvitePreview> {
        match self {
            Self::Space(space) => Some(space),
            _ => None,
        }
    }

    /// The space whose managers have to be asked, if it is so.
    fn to_ask(&self) -> Option<SpaceId> {
        let space = self.space()?;
        (space.visibility == Visibility::Request).then_some(space.space_id)
    }
}

/// Why something that was typed or opened leads into no space.
pub(crate) const fn wrong(reason: NoInvite) -> &'static str {
    match reason {
        NoInvite::Empty => "spaces:join.validation.required",
        NoInvite::Link => "spaces:join.validation.invalidLink",
        NoInvite::Path => "spaces:join.validation.linkFormat",
        NoInvite::Halves => "spaces:join.validation.qualifiedFormat",
        NoInvite::Domain => "spaces:join.validation.invalidDomain",
    }
}

/// Into a space, with an invite. Shows where it leads before somebody enters.
#[component]
pub(super) fn Join(is_shown: bool) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let api = use_api();
    let open = use_enter();
    let mut typed = use_signal(String::new);
    let mut found = use_signal(|| Found::Nothing);
    // What the server said when somebody was faster than the look at the invite.
    let mut must_ask = use_signal(|| None::<SpaceId>);
    let mut asked = use_signal(|| None::<Asked>);
    let mut message = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);

    use_resource(move || {
        let typed = typed.read().trim().to_owned();
        let api = api.read().clone();
        async move {
            let Some(api) = api.filter(|_| !typed.is_empty()) else {
                found.set(Found::Nothing);
                return;
            };
            found.set(Found::Looking);
            sleep(PAUSE).await;
            let next = match read_invite(&typed, api.origin()) {
                Ok(code) => match api.invite_preview(&code).await {
                    Ok(space) => Found::Space(space),
                    Err(failure) => Found::Wrong(texts.failure(&failure)),
                },
                Err(reason) => Found::Wrong(texts.get(wrong(reason))),
            };
            found.set(next);
        }
    });

    let go = move |id: SpaceId| {
        windows.close();
        open.call(id);
    };
    let mut went = move |entry: Entry| match entry {
        Entry::Entered(id) => go(id),
        Entry::MustAsk(id) => must_ask.set(Some(id)),
        Entry::Waiting => asked.set(Some(Asked::Waiting)),
    };
    let submit = use_callback(move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        let code = match read_invite(&typed.peek(), api.origin()) {
            Ok(code) => code,
            Err(reason) => {
                problem.set(Some(texts.get(wrong(reason))));
                return;
            }
        };
        let to_ask = must_ask().or_else(|| found.peek().to_ask());
        let words = message.peek().clone();
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            let answer = match to_ask {
                Some(id) => ask(&api, id, &words).await,
                None => Ok(None),
            };
            let entry = match answer {
                Ok(Some(outcome)) => {
                    asked.set(Some(outcome));
                    is_busy.set(false);
                    return;
                }
                // Nobody has to be asked, or not any more.
                Ok(None) => enter(&api, &code).await,
                Err(failure) => Err(failure),
            };
            is_busy.set(false);
            match entry {
                Ok(entry) => went(entry),
                Err(failure) => {
                    let inside = found.peek().space().map(|space| space.space_id);
                    match inside {
                        Some(id) if failure.code() == Some(ErrorCode::AlreadyMember) => go(id),
                        _ => problem.set(Some(texts.failure(&failure))),
                    }
                }
            }
        });
    });

    let is_request = must_ask().is_some() || found.read().to_ask().is_some();
    let label = match (is_request, is_busy()) {
        (true, true) => "spaces:join.request.sending",
        (true, false) => "spaces:join.request.send",
        (false, true) => "spaces:join.submitting",
        (false, false) => "spaces:join.submit",
    };
    let is_off = is_busy() || typed.read().trim().is_empty();
    if let Some(outcome) = asked() {
        return rsx! {
            Pane {
                is_shown,
                buttons: rsx! {
                    button {
                        r#type: "button",
                        class: "btn btn-primary",
                        onclick: move |_| windows.close(),
                        {texts.get("common:actions.done")}
                    }
                },
                if let Found::Space(space) = &*found.read() {
                    Seen { space: space.clone() }
                }
                match outcome {
                    Asked::Sent => rsx! {
                        div { role: "status", class: "note note-good", {texts.get("spaces:join.request.sent")} }
                    },
                    Asked::Waiting => rsx! {
                        div { role: "status", class: "note note-news", {texts.get("spaces:join.request.pending")} }
                    },
                }
            }
        };
    }
    rsx! {
        Pane {
            is_shown,
            buttons: rsx! {
                button {
                    r#type: "button",
                    class: "btn btn-quiet",
                    onclick: move |_| windows.close(),
                    {texts.get("common:actions.cancel")}
                }
                button {
                    r#type: "button",
                    class: "btn btn-primary",
                    disabled: is_off,
                    onclick: move |_| submit.call(()),
                    {texts.get(label)}
                }
            },
            div {
                p { class: "text-[13px] text-txt-secondary mb-2", {texts.get("spaces:join.hint")} }
                // Made anew when this way is chosen, so that it gets the focus.
                for is_first in [is_shown] {
                    Field {
                        key: "{is_first}",
                        text: typed(),
                        name: texts.get("spaces:join.hint"),
                        placeholder: texts.get("spaces:join.invitePlaceholder"),
                        most: LINK_MOST,
                        is_first,
                        onchange: move |text| {
                            typed.set(text);
                            must_ask.set(None);
                            problem.set(None);
                        },
                        onenter: submit,
                    }
                }
            }
            match &*found.read() {
                Found::Nothing => rsx! {},
                Found::Looking => rsx! {
                    div { class: "card h-[118px] flex items-center justify-center text-txt-tertiary",
                        Spinner { size: 24 }
                    }
                },
                Found::Space(space) => rsx! {
                    Seen { space: space.clone() }
                },
                Found::Wrong(reason) if problem.read().is_none() => rsx! {
                    div { role: "alert", class: "note note-danger", {reason.clone()} }
                },
                Found::Wrong(_) => rsx! {},
            }
            if let Some(problem) = problem() {
                div { role: "alert", class: "note note-danger", {problem} }
            }
            if is_request {
                div { class: "note note-news", {texts.get("spaces:join.request.notice")} }
                div {
                    SmallTitle { text: texts.get("spaces:join.request.messageLabel") }
                    Area {
                        text: message(),
                        name: texts.get("spaces:join.request.messageLabel"),
                        placeholder: texts.get("spaces:join.request.messagePlaceholder"),
                        most: MESSAGE_MOST,
                        is_off: is_busy(),
                        onchange: move |text| message.set(text),
                        onenter: submit,
                    }
                }
            }
        }
    }
}

/// The space that an invite leads to.
#[component]
fn Seen(space: InvitePreview) -> Element {
    let texts = use_texts();
    let members = u64::try_from(space.member_count).unwrap_or_default();
    let id = space.space_id.to_string();
    rsx! {
        SpaceCard {
            strip: rsx! {
                ColorStrip { id: id.clone(), color: space.avatar_color.clone() }
            },
            picture: rsx! {
                Avatar {
                    picture: space.icon,
                    name: space.space_name.clone(),
                    id,
                    color: space.avatar_color,
                    size: 64,
                    family: Family::Space,
                }
            },
            name: space.space_name,
            about: space.description,
            facts: rsx! {
                span { {texts.count("auth:join.memberCount", members)} }
                span { class: "truncate", {space.instance_name} }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn leading(visibility: Visibility) -> Found {
        Found::Space(InvitePreview {
            space_id: SpaceId::new(7),
            space_name: "Club".to_owned(),
            description: None,
            icon: None,
            avatar_color: None,
            member_count: 1,
            instance_name: "example.com".to_owned(),
            visibility,
        })
    }

    #[rstest]
    #[case(Visibility::Private, None)]
    #[case(Visibility::Public, None)]
    #[case(Visibility::Request, Some(SpaceId::new(7)))]
    fn managers_are_asked_only_where_they_want_it(
        #[case] visibility: Visibility,
        #[case] to_ask: Option<SpaceId>,
    ) {
        assert_eq!(leading(visibility).to_ask(), to_ask);
    }

    #[test]
    fn nobody_is_asked_before_the_space_is_known() {
        assert_eq!(Found::Nothing.to_ask(), None);
        assert_eq!(Found::Looking.to_ask(), None);
        assert_eq!(Found::Wrong(String::new()).to_ask(), None);
    }
}
