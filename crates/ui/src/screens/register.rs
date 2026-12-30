use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::{Token, api::Api, time::sleep};
use veyvox_domain::accounts::{
    AVATAR_COLORS, NAME_MAX, NAME_MIN, NameProblem, PASSWORD_MIN, check_name, is_long_enough,
};
use veyvox_protocol::{AuthResponse, BadInvite, InviteAnswer, RegisterRequest};

use super::{
    field::{Field, Heading, MainButton, Sentence, use_countdown},
    portrait::{Portrait, PortraitChoice},
    sign_in::seconds_to_wait,
};
use crate::{
    host::now_ms,
    parts::{Problem, Waiting, person_gradient},
    terms::{has_other_terms, use_agreement},
    texts::{Texts, use_texts},
};

/// The server is asked once somebody stops typing.
const TYPING: Duration = Duration::from_millis(500);

/// Makes a new account, in two steps.
#[component]
pub(super) fn Register(
    api: Api,
    /// Nobody can sign up here without one.
    needs_invite: bool,
    onenter: EventHandler<AuthResponse>,
    /// The terms are others than those that were agreed to.
    onoutdated: EventHandler<()>,
    /// Somebody has an account already.
    onleave: EventHandler<()>,
) -> Element {
    let texts = use_texts();
    use_context_provider(Draft::new);
    let mut is_second = use_signal(|| false);
    let dot = |is_here: bool| {
        if is_here {
            "bg-accent-primary"
        } else {
            "bg-txt-tertiary/30"
        }
    };
    rsx! {
        div { class: "flex justify-center gap-2 mb-5",
            for is_here in [!is_second(), is_second()] {
                div { class: "w-2 h-2 rounded-full transition-colors duration-300 {dot(is_here)}" }
            }
        }
        if is_second() {
            Look { api, onenter, onoutdated, onback: move |()| is_second.set(false) }
        } else {
            Heading { title: texts.get("auth:register.title"), subtitle: "" }
            Credentials { api, needs_invite, onnext: move |()| is_second.set(true) }
            Sentence { pieces: texts.pieces("auth:register.loginPrompt", &[]), onclick: onleave }
        }
    }
}

/// What somebody wrote so far.
#[derive(Clone, Copy)]
struct Draft {
    name: Signal<String>,
    password: Signal<String>,
    repeated: Signal<String>,
    invite: Signal<String>,
    shown_name: Signal<String>,
    color: Signal<&'static str>,
    portrait: Signal<Option<Portrait>>,
}

impl Draft {
    fn new() -> Self {
        Self {
            name: Signal::new(String::new()),
            password: Signal::new(String::new()),
            repeated: Signal::new(String::new()),
            invite: Signal::new(String::new()),
            shown_name: Signal::new(String::new()),
            color: Signal::new(any_color()),
            portrait: Signal::new(None),
        }
    }
}

/// One that not everybody starts with.
fn any_color() -> &'static str {
    let second = usize::try_from(now_ms() / 1000).unwrap_or_default();
    AVATAR_COLORS[second % AVATAR_COLORS.len()]
}

/// What is known of the name somebody types.
#[derive(Debug, Clone, PartialEq)]
enum NameState {
    Unknown,
    Asking,
    Free,
    Taken,
    /// Why nobody can have it.
    Bad(String),
}

/// What is known of the invite somebody types.
#[derive(Debug, Clone, PartialEq)]
enum InviteState {
    Unknown,
    Asking,
    /// The name of the invite, if it has one.
    Good(String),
    Bad(BadInvite),
}

/// The name, the password, and maybe an invite.
#[component]
fn Credentials(api: Api, needs_invite: bool, onnext: EventHandler<()>) -> Element {
    let texts = use_texts();
    let draft: Draft = use_context();
    let mut problem = use_signal(|| None::<String>);
    let state = use_name_state(api.clone(), draft.name, texts);
    let invite = use_invite(api, draft.invite);

    let is_invited = !needs_invite || matches!(*invite.read(), InviteState::Good(_));
    let is_name_bad = matches!(*state.read(), NameState::Taken | NameState::Bad(_));
    let next = use_callback(move |()| {
        if is_name_bad || !is_invited {
            return;
        }
        let wrong = wrong_credentials(&draft, texts);
        if wrong.is_none() {
            onnext.call(());
        }
        problem.set(wrong);
    });
    rsx! {
        if let Some(problem) = problem() {
            Problem { text: problem }
        }
        if needs_invite {
            InviteEntry { state: invite() }
        }
        Field {
            label: texts.get("common:labels.username"),
            text: draft.name,
            is_first: true,
            onenter: next,
            NameHint { state: state() }
        }
        Field {
            label: texts.get("common:labels.password"),
            text: draft.password,
            is_secret: true,
            onenter: next,
        }
        Field {
            label: texts.get("auth:fields.confirmPassword"),
            text: draft.repeated,
            is_secret: true,
            onenter: next,
        }
        MainButton {
            text: texts.get("common:actions.continue"),
            is_off: is_name_bad || !is_invited,
            onclick: next,
        }
        if needs_invite && draft.invite.read().trim().is_empty() {
            div { class: "text-xs text-txt-tertiary mt-2", {texts.get("auth:register.invite.required")} }
        }
    }
}

/// Why somebody cannot go on yet.
fn wrong_credentials(draft: &Draft, texts: Texts) -> Option<String> {
    if draft.name.read().trim().is_empty() {
        return Some(texts.get("auth:validation.usernameRequired"));
    }
    if let Err(problem) = check_name(&draft.name.read()) {
        return Some(name_problem(problem, texts));
    }
    let password = draft.password.read();
    if password.is_empty() {
        Some(texts.get("auth:validation.passwordRequired"))
    } else if !is_long_enough(&password) {
        Some(texts.fill(
            "auth:validation.passwordMinLength",
            &[("min", &PASSWORD_MIN)],
        ))
    } else if *password != *draft.repeated.read() {
        Some(texts.get("auth:validation.passwordMismatch"))
    } else {
        None
    }
}

fn name_problem(problem: NameProblem, texts: Texts) -> String {
    match problem {
        NameProblem::Length => texts.fill(
            "auth:validation.usernameLength",
            &[("min", &NAME_MIN), ("max", &NAME_MAX)],
        ),
        NameProblem::Characters => texts.get("auth:validation.usernameCharset"),
    }
}

/// Follows the name while it is typed.
fn use_name_state(api: Api, name: Signal<String>, texts: Texts) -> Signal<NameState> {
    let mut state = use_signal(|| NameState::Unknown);
    use_resource(move || {
        let api = api.clone();
        let typed = name();
        async move {
            if typed.trim().is_empty() {
                state.set(NameState::Unknown);
                return;
            }
            let name = match check_name(&typed) {
                Ok(name) => name,
                Err(problem) => {
                    state.set(NameState::Bad(name_problem(problem, texts)));
                    return;
                }
            };
            state.set(NameState::Asking);
            sleep(TYPING).await;
            state.set(match api.check_name(&name).await {
                Ok(answer) if answer.available => NameState::Free,
                Ok(answer) => match answer.reason {
                    Some(reason) => NameState::Bad(reason),
                    None => NameState::Taken,
                },
                // The server says it again when somebody signs up.
                Err(_) => NameState::Unknown,
            });
        }
    });
    state
}

/// Follows the invite while it is typed.
fn use_invite(api: Api, invite: Signal<String>) -> Signal<InviteState> {
    let mut state = use_signal(|| InviteState::Unknown);
    use_resource(move || {
        let api = api.clone();
        let typed = invite();
        async move {
            let token = invite_token(&typed).to_owned();
            if token.is_empty() {
                state.set(InviteState::Unknown);
                return;
            }
            state.set(InviteState::Asking);
            sleep(TYPING).await;
            state.set(match api.check_invite(&token).await {
                Ok(InviteAnswer {
                    valid: true, name, ..
                }) => InviteState::Good(name.unwrap_or_default()),
                Ok(answer) => InviteState::Bad(answer.reason.unwrap_or(BadInvite::Invalid)),
                Err(_) => InviteState::Bad(BadInvite::Invalid),
            });
        }
    });
    state
}

/// The code in what somebody pasted, which can be a whole link.
fn invite_token(typed: &str) -> &str {
    let typed = typed.trim();
    let Some((_, query)) = typed.split_once('?') else {
        return typed;
    };
    let of_link = query
        .split(['&', '#'])
        .find_map(|part| part.strip_prefix("invite="));
    of_link.unwrap_or(typed)
}

#[component]
fn NameHint(state: NameState) -> Element {
    let texts = use_texts();
    let (color, text) = match state {
        NameState::Unknown => return rsx! {},
        NameState::Asking => (
            "text-txt-tertiary",
            texts.get("auth:validation.usernameChecking"),
        ),
        NameState::Free => (
            "text-status-online",
            texts.get("auth:validation.usernameAvailable"),
        ),
        NameState::Taken => (
            "text-txt-danger",
            texts.get("auth:validation.usernameTaken"),
        ),
        NameState::Bad(why) => ("text-txt-danger", why),
    };
    rsx! {
        div { class: "mt-1.5 flex items-center gap-1.5 text-xs {color}",
            span { {text} }
        }
    }
}

#[component]
fn InviteEntry(state: InviteState) -> Element {
    let texts = use_texts();
    let mut draft: Draft = use_context();
    let (color, text) = match state {
        InviteState::Unknown => ("", None),
        InviteState::Asking => (
            "text-txt-tertiary",
            Some(texts.get("auth:register.invite.checking")),
        ),
        InviteState::Good(name) => (
            "text-status-online flex items-center gap-1",
            Some(texts.fill("auth:register.invite.valid", &[("name", &name)])),
        ),
        InviteState::Bad(why) => (
            "text-txt-danger",
            Some(texts.get(match why {
                BadInvite::Expired => "auth:register.invite.expired",
                BadInvite::Exhausted => "auth:register.invite.exhausted",
                BadInvite::Invalid => "auth:register.invite.invalidCode",
            })),
        ),
    };
    rsx! {
        div { class: "mb-4 p-3 rounded-lg bg-surface-elevated border border-tint/[0.06] space-y-2",
            div { class: "text-sm text-txt-secondary", {texts.get("auth:register.invite.closedNotice")} }
            input {
                class: "input-standard w-full px-3 py-2 text-sm",
                r#type: "text",
                value: "{draft.invite}",
                placeholder: texts.get("auth:register.invite.placeholder"),
                "aria-label": texts.get("auth:register.invite.placeholder"),
                oninput: move |event| draft.invite.set(event.value()),
            }
            if let Some(text) = text {
                div { class: "text-xs {color}", {text} }
            }
        }
    }
}

/// The name to show, a colour and maybe a picture. Then the account is made.
#[component]
fn Look(
    api: Api,
    onenter: EventHandler<AuthResponse>,
    onoutdated: EventHandler<()>,
    onback: EventHandler<()>,
) -> Element {
    let texts = use_texts();
    let agreement = use_agreement();
    let draft: Draft = use_context();
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let mut seconds = use_countdown();

    // Whether with the name and the colour, or without.
    let submit = use_callback(move |is_personal: bool| {
        if is_busy() || seconds() > 0 {
            return;
        }
        let api = api.clone();
        let shown_name = draft.shown_name.read().trim().to_owned();
        let invite = invite_token(&draft.invite.read()).to_owned();
        let request = RegisterRequest {
            username: draft.name.read().trim().to_owned(),
            password: draft.password.read().clone(),
            display_name: (is_personal && !shown_name.is_empty()).then_some(shown_name),
            avatar_color: is_personal.then(|| draft.color.read().to_string()),
            invite_token: (!invite.is_empty()).then_some(invite),
            accepted_terms: agreement.with(api.origin()),
        };
        let portrait = draft.portrait.peek().clone().filter(|_| is_personal);
        problem.set(None);
        spawn(async move {
            is_busy.set(true);
            let answer = api.register(&request).await;
            if let (Ok(answer), Some(portrait)) = (&answer, portrait) {
                portrait.give(&api, Token::new(answer.token.clone())).await;
            }
            is_busy.set(false);
            match answer {
                Ok(answer) => onenter.call(answer),
                Err(failure) => {
                    if let Some(wait) = seconds_to_wait(&failure) {
                        seconds.set(wait);
                        return;
                    }
                    problem.set(Some(texts.failure(&failure)));
                    if has_other_terms(&failure) {
                        onoutdated.call(());
                    }
                }
            }
        });
    });

    let name = draft.name.read().trim().to_owned();
    let shown_name = draft.shown_name.read().trim().to_owned();
    let wait = texts.fill(
        "auth:register.rateLimited.retryIn",
        &[("seconds", &seconds())],
    );
    let is_off = is_busy() || seconds() > 0;
    let link = "text-sm text-txt-tertiary hover:text-txt-secondary transition-colors disabled:opacity-50 py-2 px-1 -mx-1 touch:min-h-10";
    rsx! {
        Heading {
            title: texts.get("auth:register.personalize.title"),
            subtitle: texts.get("auth:register.personalize.subtitle"),
        }
        if seconds() > 0 {
            Waiting { title: texts.get("auth:register.rateLimited.title"), text: wait.clone() }
        }
        if let Some(problem) = problem() {
            Problem { text: problem }
        }
        PortraitChoice {
            portrait: draft.portrait,
            name: if shown_name.is_empty() { name.clone() } else { shown_name },
            color: draft.color.read().to_string(),
        }
        Field {
            label: texts.get("common:labels.displayName"),
            text: draft.shown_name,
            is_needed: false,
            is_first: true,
            placeholder: if name.is_empty() { texts.get("auth:fields.displayNamePlaceholder") } else { name },
            onenter: move |()| submit(true),
        }
        ColorChoice { color: draft.color }
        MainButton {
            text: if seconds() > 0 {
                wait
            } else if is_busy() {
                texts.get("auth:register.submitting")
            } else {
                texts.get("auth:register.submit")
            },
            is_off,
            onclick: move |()| submit(true),
        }
        div { class: "flex items-center justify-between mt-3",
            button {
                r#type: "button",
                class: link,
                disabled: is_busy(),
                onclick: move |_| {
                    if !is_busy() {
                        onback.call(());
                    }
                },
                {texts.get("common:actions.back")}
            }
            button {
                r#type: "button",
                class: link,
                disabled: is_off,
                onclick: move |_| submit(false),
                {texts.get("auth:register.skip")}
            }
        }
    }
}

#[component]
fn ColorChoice(color: Signal<&'static str>) -> Element {
    let texts = use_texts();
    let look = |name: &str| {
        let gradient = person_gradient("", Some(name));
        let (border, ring) = if *color.read() == name {
            ("white", format!("0 0 0 2px {}40", gradient.glow))
        } else {
            ("transparent", "none".to_owned())
        };
        format!(
            "background:{};border-color:{border};box-shadow:{ring}",
            gradient.css()
        )
    };
    rsx! {
        div { class: "mb-6",
            label { class: "block text-xs font-bold text-txt-secondary uppercase mb-2",
                {texts.get("auth:fields.avatarColor")}
            }
            div { class: "flex gap-2.5 justify-center",
                for name in AVATAR_COLORS.iter().copied() {
                    button {
                        key: "{name}",
                        r#type: "button",
                        class: "w-8 h-8 rounded-full border-2 transition-all hover:scale-110 touch:h-10 touch:w-10",
                        style: look(name),
                        title: texts.get(&format!("common:colors.{name}")),
                        onclick: move |_| color.set(name),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(" 0123456789abcdefghijkl ", "0123456789abcdefghijkl")]
    #[case(
        "https://example.com/register?invite=0123456789abcdefghijkl",
        "0123456789abcdefghijkl"
    )]
    #[case("https://example.com/register?x=1&invite=abc#y", "abc")]
    #[case("", "")]
    fn an_invite_can_be_pasted_as_a_link(#[case] typed: &str, #[case] token: &str) {
        assert_eq!(invite_token(typed), token);
    }
}
