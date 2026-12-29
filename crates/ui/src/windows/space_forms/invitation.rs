use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::{ErrorCode, Visibility, spaces::InvitePreview};

use super::{
    enter::use_enter,
    entry::{Asked, Entry, MESSAGE_MOST, ask, enter},
};
use crate::{
    account::{use_api, use_view},
    desk::use_desk,
    layers::Dialog,
    parts::{Avatar, Drawn, Family, Spinner},
    screens::Card,
    texts::use_texts,
    windows::{
        space_parts::{Area, Failed},
        use_windows,
    },
};

/// How long it says that one is in the space already before it opens it.
const PAUSE: Duration = Duration::from_secs(2);
const BUTTON: &str =
    "bg-accent-primary hover:bg-accent-primary/80 text-white font-medium rounded transition-colors";

/// What is said below the space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Preview,
    Inside,
    Asked(Asked),
}

/// Where an invite leads that somebody opened, and the way in.
#[component]
pub(in super::super) fn Invitation(
    code: ReadSignal<String>,
    /// Whether it is all there is to see, and not above something else.
    #[props(default)]
    is_page: bool,
) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let api = use_api();
    let preview = use_resource(move || async move {
        let api = api.peek().clone()?;
        let code = code.peek().clone();
        Some(api.invite_preview(&code).await)
    });
    let shown = match &*preview.read() {
        None | Some(None) => rsx! {
            Loading {}
        },
        Some(Some(Ok(space))) => rsx! {
            Way { space: space.clone(), code, is_page }
        },
        Some(Some(Err(failure))) => rsx! {
            Invalid { reason: texts.failure(failure), Leave {} }
        },
    };
    if is_page {
        return rsx! {
            div { class: "fixed inset-0 z-[60]", Card { {shown} } }
        };
    }
    rsx! {
        Dialog { onclose: move |()| windows.close(),
            div { class: "p-4", {shown} }
        }
    }
}

/// Until the server said where the invite leads.
#[component]
pub(crate) fn Loading() -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "flex flex-col items-center py-8 text-accent-primary",
            Spinner { size: 40 }
            p { class: "text-txt-tertiary mt-4", {texts.get("auth:join.loading")} }
        }
    }
}

/// The way back to what was open.
#[component]
fn Leave() -> Element {
    let texts = use_texts();
    let windows = use_windows();
    rsx! {
        button {
            r#type: "button",
            class: "px-6 py-2.5 {BUTTON}",
            onclick: move |_| windows.close(),
            {texts.get("auth:join.invalid.backToApp")}
        }
    }
}

/// The invite leads nowhere, and what else there is to do.
#[component]
pub(crate) fn Invalid(reason: String, children: Element) -> Element {
    const WARNING: &str = "M12 9v3.75m-9.303 3.376c-.866 1.5.217 3.374 1.948 3.374h14.71c1.73 0 2.813-1.874 1.948-3.374L13.949 3.378c-.866-1.5-3.032-1.5-3.898 0L2.697 16.126zM12 15.75h.007v.008z";
    let texts = use_texts();
    rsx! {
        div { class: "text-center",
            div { class: "w-16 h-16 mx-auto mb-4 rounded-full bg-accent-rose/10 flex items-center justify-center",
                Drawn {
                    shape: WARNING,
                    size: 32,
                    line: 1.5,
                    class: "text-accent-rose",
                }
            }
            h1 { class: "text-xl font-bold text-txt-primary mb-2",
                {texts.get("auth:join.invalid.title")}
            }
            p { class: "text-txt-secondary text-sm mb-6", {reason} }
            {children}
        }
    }
}

/// What there is to know about a space before one is in it.
#[component]
pub(crate) fn Preview(space: InvitePreview, must_ask: bool) -> Element {
    let texts = use_texts();
    let members = u64::try_from(space.member_count).unwrap_or_default();
    rsx! {
        div { class: "text-center mb-6",
            div { class: "flex justify-center mb-4",
                Avatar {
                    picture: space.icon,
                    name: space.space_name.clone(),
                    id: "{space.space_id}",
                    color: space.avatar_color,
                    size: 72,
                    family: Family::Space,
                }
            }
            p { class: "text-xs text-txt-tertiary uppercase tracking-wide mb-1",
                if must_ask {
                    {texts.get("auth:join.invitedToRequest")}
                } else {
                    {texts.get("auth:join.invitedTo")}
                }
            }
            h1 { class: "text-2xl font-bold text-txt-primary break-words", {space.space_name} }
            if let Some(description) = space.description {
                p { class: "text-txt-secondary text-sm mt-2 break-words", {description} }
            }
            div { class: "flex items-center justify-center gap-4 mt-3 text-xs text-txt-tertiary",
                span { class: "flex items-center gap-1",
                    span { class: "w-2 h-2 rounded-full bg-txt-tertiary/40" }
                    {texts.count("auth:join.memberCount", members)}
                }
                span { {space.instance_name} }
            }
        }
    }
}

#[component]
fn Way(space: InvitePreview, code: ReadSignal<String>, is_page: bool) -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let windows = use_windows();
    let api = use_api();
    let open = use_enter();
    let id = space.space_id;
    let mut step = use_signal(|| Step::Preview);
    // The space whose managers have to be asked, if it is so.
    let mut asked = use_signal(|| (space.visibility == Visibility::Request).then_some(id));
    let mut message = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let me = use_view(|world| {
        let me = world.me();
        let picture = (me.avatar.clone(), me.avatar_color.clone());
        (
            me.id,
            me.shown_name().to_owned(),
            me.username.clone(),
            picture,
        )
    });
    let submit = use_callback(move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        let code = code.peek().clone();
        let words = message.peek().clone();
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            let mut answer = Ok(None);
            if let Some(space) = asked() {
                answer = ask(&api, space, &words).await;
            }
            let entry = match answer {
                Ok(Some(outcome)) => {
                    step.set(Step::Asked(outcome));
                    is_busy.set(false);
                    return;
                }
                Ok(None) => enter(&api, &code).await,
                Err(failure) => Err(failure),
            };
            match entry {
                Ok(Entry::Entered(id)) => {
                    windows.close();
                    open.call(id);
                }
                Ok(Entry::MustAsk(space)) => asked.set(Some(space)),
                Ok(Entry::Waiting) => step.set(Step::Asked(Asked::Waiting)),
                Err(failure) if failure.code() == Some(ErrorCode::AlreadyMember) => {
                    step.set(Step::Inside);
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_busy.set(false);
        });
    });
    let Some((my_id, my_name, username, (picture, color))) = me else {
        return rsx! {};
    };
    let must_ask = asked().is_some();
    let named = [("name", &my_name as &dyn std::fmt::Display)];
    let label = match (must_ask, is_busy()) {
        (true, true) => texts.get("auth:join.request.sending"),
        (true, false) => texts.fill("auth:join.request.askAs", &named),
        (false, true) => texts.get("auth:join.joining"),
        (false, false) => texts.fill("auth:join.joinAs", &named),
    };
    let name = space.space_name.clone();
    rsx! {
        div {
            Preview { space, must_ask }
            if let Some(problem) = problem() {
                div { class: "mb-4", Failed { text: problem } }
            }
            match step() {
                Step::Preview => rsx! {
                    if must_ask {
                        p { class: "mb-3 text-center text-txt-secondary text-sm",
                            {texts.get("auth:join.request.notice")}
                        }
                    }
                    div { class: "space-y-3",
                        div { class: "flex items-center gap-3 bg-surface-input rounded-lg p-3",
                            Avatar { picture, name: my_name.clone(), id: "{my_id}", color, size: 40 }
                            div { class: "min-w-0",
                                p { class: "text-txt-primary font-medium text-sm truncate", {my_name.clone()} }
                                p { class: "text-txt-tertiary text-xs truncate", "@{username}" }
                            }
                        }
                        if must_ask {
                            Area {
                                text: message(),
                                name: texts.get("auth:join.request.messageLabel"),
                                placeholder: texts.get("auth:join.request.messagePlaceholder"),
                                rows: 2,
                                most: MESSAGE_MOST,
                                class: "input-standard w-full py-2 text-sm resize-none",
                                is_off: is_busy(),
                                onchange: move |text| message.set(text),
                                onenter: submit,
                            }
                        }
                        button {
                            r#type: "button",
                            class: "w-full py-2.5 {BUTTON} disabled:opacity-50",
                            disabled: is_busy(),
                            onclick: move |_| submit.call(()),
                            {label}
                        }
                        if is_page {
                            p { class: "text-center text-xs text-txt-tertiary",
                                {texts.get("auth:join.notYou")}
                                " "
                                button {
                                    r#type: "button",
                                    class: "text-accent-primary hover:underline",
                                    onclick: move |_| desk.sign_out(),
                                    {texts.get("auth:join.switchAccount")}
                                }
                            }
                        }
                    }
                },
                Step::Inside => rsx! {
                    Inside { id, name }
                },
                Step::Asked(outcome) => rsx! {
                    Done {
                        title: texts
                            .fill(
                                match outcome {
                                    Asked::Sent => "auth:join.requestSent.title",
                                    Asked::Waiting => "auth:join.requestSent.pendingTitle",
                                },
                                &[("space", &name)],
                            ),
                        text: texts.get("auth:join.requestSent.body"),
                        Leave {}
                    }
                },
            }
        }
    }
}

/// Says that there is nothing left to do here.
#[component]
fn Done(title: String, text: String, children: Element) -> Element {
    const DONE: &str = "M5 13l4 4L19 7";
    rsx! {
        div { role: "status", class: "text-center",
            div { class: "w-12 h-12 mx-auto mb-3 rounded-full bg-accent-mint/10 flex items-center justify-center",
                Drawn { shape: DONE, size: 24, class: "text-accent-mint" }
            }
            p { class: "text-txt-primary font-medium mb-1", {title} }
            p { class: "text-txt-tertiary text-xs mb-4", {text} }
            {children}
        }
    }
}

/// One is in the space already, and goes there by oneself.
#[component]
fn Inside(id: SpaceId, name: String) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let open = use_enter();
    let go = move || {
        windows.close();
        open.call(id);
    };
    use_future(move || async move {
        sleep(PAUSE).await;
        go();
    });
    rsx! {
        Done {
            title: texts.fill("auth:join.alreadyMember.title", &[("space", &name)]),
            text: texts.get("auth:join.alreadyMember.redirecting"),
            button {
                r#type: "button",
                class: "px-6 py-2.5 {BUTTON}",
                onclick: move |_| go(),
                {texts.fill("auth:join.alreadyMember.go", &[("space", &name)])}
            }
        }
    }
}
