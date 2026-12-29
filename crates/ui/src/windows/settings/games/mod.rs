//! The say of a person over the games others see them play.

mod found;
mod list;
mod manual;

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;

use self::{
    found::{Detected, Renamed, Unknown},
    list::Order,
    manual::Manual,
};
use crate::{
    activity::{Program, use_activities},
    parts::TextField,
};

const MAIN: &str = "px-3 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-xs font-medium rounded-lg transition-colors disabled:opacity-50 disabled:cursor-not-allowed touch:min-h-10";
const QUIET: &str = "text-xs text-txt-tertiary hover:text-txt-secondary transition-colors";
const FIELD: &str = "input-standard flex-1 min-w-0 px-2.5 py-1.5 text-sm";
/// How often it is looked for programs nobody knows while this is on the screen.
const LOOK: Duration = Duration::from_secs(5);

/// The games of this account: those that run, those they added, and what others see.
#[component]
pub(super) fn Games() -> Element {
    let activities = use_activities();
    let mut unknown = use_signal(Vec::<Program>::new);
    use_future(move || async move {
        let Some(detector) = activities.detector() else {
            return;
        };
        loop {
            let programs = detector.unknown_programs();
            if *unknown.peek() != programs {
                unknown.set(programs);
            }
            sleep(LOOK).await;
        }
    });
    let choices = activities.choices();
    let running = activities.running();

    rsx! {
        div { class: "mt-3 pt-3 border-t border-tint/[0.06] space-y-4",
            Order { running: running.clone(), choices: choices.clone() }
            Manual { running: running.clone(), choices: choices.clone() }
            Unknown { programs: unknown(), choices: choices.clone() }
            Detected { running, choices: choices.clone() }
            Renamed { names: choices.names().to_vec() }
        }
    }
}

/// What a part is about.
#[component]
fn About(title: String, #[props(default)] hint: Option<String>) -> Element {
    rsx! {
        div { class: "text-sm text-txt-primary", {title} }
        if let Some(hint) = hint {
            div { class: "text-xs text-txt-tertiary mt-0.5", {hint} }
        }
    }
}

/// A field for the name of a game. Enter does what the button beside it does.
#[component]
fn NameField(
    text: String,
    name: String,
    #[props(default)] placeholder: String,
    onchange: Callback<String>,
    ondone: Callback<()>,
) -> Element {
    rsx! {
        TextField {
            text,
            most: veyvox_client::activity::LONGEST_NAME,
            name,
            placeholder,
            class: FIELD,
            onchange,
            onkeydown: move |event: KeyboardEvent| {
                if event.key() == Key::Named(NamedKey::Enter) {
                    event.prevent_default();
                    ondone.call(());
                }
            },
        }
    }
}
