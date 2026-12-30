//! Another password for the own account.

use dioxus::prelude::*;
use tokio::sync::oneshot;
use veyvox_domain::accounts::{PASSWORD_MIN, is_long_enough};
use veyvox_protocol::ChangePassword;

use super::Label;
use crate::{
    account::use_api,
    desk::use_desk,
    parts::{Drawn, Group, Tone, use_toasts},
    texts::use_texts,
};

const EYE: &str = "M15 12a3 3 0 11-6 0 3 3 0 016 0zM2.458 12C3.732 7.943 7.523 5 12 5c4.478 0 8.268 2.943 9.542 7-1.274 4.057-5.064 7-9.542 7-4.477 0-8.268-2.943-9.542-7z";
const CLOSED_EYE: &str = "M13.875 18.825A10.05 10.05 0 0112 19c-4.478 0-8.268-2.943-9.543-7a9.97 9.97 0 011.563-3.029m5.858.908a3 3 0 114.243 4.243M9.878 9.878l4.242 4.242M9.878 9.878L3 3m6.878 6.878L21 21";

/// Why the new password cannot be used, before the server is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrong {
    TooShort,
    /// The second time it was written in another way.
    Different,
}

fn check(new: &str, again: &str) -> Result<(), Wrong> {
    if !is_long_enough(new) {
        return Err(Wrong::TooShort);
    }
    if new != again {
        return Err(Wrong::Different);
    }
    Ok(())
}

/// Changes the password. Every other device is signed out by it, and this one goes on.
#[component]
pub(super) fn Password() -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let desk = use_desk();
    let api = use_api();
    let current = use_signal(String::new);
    let new = use_signal(String::new);
    let again = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let is_whole = [current, new, again]
        .iter()
        .all(|text| !text.read().is_empty());

    let change = use_callback(move |()| {
        let is_whole = [current, new, again]
            .iter()
            .all(|text| !text.peek().is_empty());
        if !is_whole || is_busy() {
            return;
        }
        problem.set(None);
        if let Err(wrong) = check(&new.peek(), &again.peek()) {
            let text = match wrong {
                Wrong::TooShort => texts.fill(
                    "settings:account.password.tooShort",
                    &[("min", &PASSWORD_MIN)],
                ),
                Wrong::Different => texts.get("settings:account.password.mismatch"),
            };
            problem.set(Some(text));
            return;
        }
        let Some(api) = api.peek().clone() else {
            return;
        };
        let request = ChangePassword {
            current_password: current.peek().clone(),
            new_password: new.peek().clone(),
        };
        is_busy.set(true);

        // The old token ends with the answer. The new one must not be lost with the window.
        let (tell, told) = oneshot::channel();
        desk.spawn(async move {
            let failure = match api.change_password(&request).await {
                Ok(token) => {
                    desk.renew(token);
                    toasts.show(
                        Tone::Success,
                        texts.get("settings:account.password.changed"),
                    );
                    None
                }
                Err(failure) => Some(texts.failure(&failure)),
            };
            // Nobody listens any more if the window is closed.
            let _ = tell.send(failure);
        });
        spawn(async move {
            let failure = told.await.unwrap_or_default();
            if failure.is_none() {
                for mut text in [current, new, again] {
                    text.set(String::new());
                }
            }
            problem.set(failure);
            is_busy.set(false);
        });
    });
    rsx! {
        Group { title: texts.get("common:labels.password"),
            div { class: "space-y-3 pt-3",
                Secret {
                    label: texts.get("settings:account.password.current.label"),
                    placeholder: texts.get("settings:account.password.current.placeholder"),
                    text: current,
                    can_be_seen: true,
                    onenter: change,
                }
                Secret {
                    label: texts.get("settings:account.password.new.label"),
                    placeholder: texts
                        .fill("settings:account.password.new.placeholder", &[("min", &PASSWORD_MIN)]),
                    text: new,
                    can_be_seen: true,
                    onenter: change,
                }
                Secret {
                    label: texts.get("settings:account.password.confirm.label"),
                    placeholder: texts.get("settings:account.password.confirm.placeholder"),
                    text: again,
                    can_be_seen: false,
                    onenter: change,
                }
                if let Some(problem) = problem() {
                    div {
                        role: "alert",
                        class: "p-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-xs",
                        {problem}
                    }
                }
                button {
                    r#type: "button",
                    class: "px-4 py-2 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-lg transition-colors disabled:opacity-50 disabled:cursor-not-allowed touch:min-h-10",
                    disabled: is_busy() || !is_whole,
                    onclick: move |_| change.call(()),
                    if is_busy() {
                        {texts.get("settings:account.password.submitting")}
                    } else {
                        {texts.get("settings:account.password.submit")}
                    }
                }
            }
        }
    }
}

/// A field for a password.
#[component]
fn Secret(
    label: String,
    placeholder: String,
    text: Signal<String>,
    /// Whether there is an eye to look at it with.
    can_be_seen: bool,
    onenter: Callback<()>,
) -> Element {
    let texts = use_texts();
    let mut text = text;
    let mut is_seen = use_signal(|| false);
    let eye = if is_seen() {
        "settings:account.password.hide"
    } else {
        "settings:account.password.show"
    };
    rsx! {
        div {
            Label { text: label.clone() }
            div { class: "relative",
                input {
                    r#type: if is_seen() { "text" } else { "password" },
                    class: "input-standard block w-full",
                    class: if can_be_seen { "pr-10" },
                    "aria-label": label,
                    value: "{text}",
                    placeholder,
                    oninput: move |event| text.set(event.value()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Enter) {
                            onenter.call(());
                        }
                    },
                }
                if can_be_seen {
                    button {
                        r#type: "button",
                        class: "absolute right-2.5 top-1/2 -translate-y-1/2 text-txt-tertiary hover:text-txt-secondary transition-colors",
                        "aria-label": texts.get(eye),
                        onclick: move |_| is_seen.toggle(),
                        Drawn { shape: if is_seen() { CLOSED_EYE } else { EYE }, size: 16 }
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
    #[case("battery staple", "battery staple", Ok(()))]
    #[case("battery staple", "battery stable", Err(Wrong::Different))]
    #[case("staple", "staple", Err(Wrong::TooShort))]
    #[case("staple", "battery", Err(Wrong::TooShort))]
    fn a_new_password_is_long_and_written_twice(
        #[case] new: &str,
        #[case] again: &str,
        #[case] expected: Result<(), Wrong>,
    ) {
        assert_eq!(check(new, again), expected);
    }
}
