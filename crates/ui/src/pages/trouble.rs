use dioxus::prelude::*;

use super::{EngineState, Library, Missing, Page};
use crate::{host::use_host, texts::use_texts};

/// What is to say while there is nothing to see of a page: what it runs on comes, or cannot be
/// had, or the page broke. Goes over the page, and is nothing as long as all is well.
#[component]
pub(crate) fn EngineTrouble(
    page: Page,
    /// Where a browser shows the same.
    address: String,
    onretry: Callback<()>,
) -> Element {
    const BUTTON: &str = "min-h-8 px-3 py-1.5 rounded-lg text-xs font-semibold transition-colors";
    let texts = use_texts();
    let host = use_host();
    let library: Library = use_context();
    let Some(told) = Told::of(library.engine(), page) else {
        return rsx! {};
    };
    let text = match told {
        Told::Loading(percent) => texts.fill("native:engine.loading", &[("percent", &percent)]),
        Told::Unpacking => texts.get("native:engine.unpacking"),
        Told::Missing(why) => texts.get(reason(why)),
    };
    rsx! {
        div {
            role: "status",
            class: "absolute inset-0 z-10 flex flex-col items-center justify-center gap-3 p-3 bg-surface-base text-center",
            p { class: "text-sm text-txt-secondary max-w-sm", {text} }
            if let Told::Loading(percent) = told {
                div { class: "w-48 max-w-full h-1 rounded-full bg-tint/10 overflow-hidden",
                    div { class: "h-full bg-accent-primary rounded-full", style: "width:{percent}%" }
                }
            }
            if let Told::Missing(why) = told {
                div { class: "flex flex-wrap items-center justify-center gap-2",
                    // Nothing changes by itself where there is none.
                    if why != Missing::NotMade {
                        button {
                            r#type: "button",
                            class: "{BUTTON} bg-accent-primary hover:bg-accent-primary-hover text-white",
                            onclick: move |event| {
                                event.stop_propagation();
                                onretry.call(());
                            },
                            {texts.get("common:actions.tryAgain")}
                        }
                    }
                    button {
                        r#type: "button",
                        class: "{BUTTON} glass text-txt-secondary hover:text-txt-primary",
                        onclick: move |event| {
                            event.stop_propagation();
                            host.open_link(&address);
                        },
                        {texts.get("native:engine.openInBrowser")}
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    /// In percent.
    Loading(u64),
    Unpacking,
    Missing(Missing),
}

impl Told {
    fn of(engine: EngineState, page: Page) -> Option<Self> {
        if !page.is_open() {
            return None;
        }
        match engine {
            EngineState::Loading { received, total } => Some(Self::Loading(share(received, total))),
            EngineState::Unpacking => Some(Self::Unpacking),
            EngineState::Missing(why) if page.look().has_failed => Some(Self::Missing(why)),
            _ => page
                .look()
                .has_failed
                .then_some(Self::Missing(Missing::Broken)),
        }
    }
}

/// So much of all, in percent.
fn share(received: u64, total: u64) -> u64 {
    (received.saturating_mul(100) / total.max(1)).min(100)
}

const fn reason(why: Missing) -> &'static str {
    match why {
        Missing::NotLoaded => "native:engine.notLoaded",
        Missing::NotMade => "native:engine.notMade",
        Missing::NoRoom => "native:engine.noRoom",
        Missing::Broken => "native:engine.broken",
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(0, 0, 0)]
    #[case(50, 200, 25)]
    #[case(300, 200, 100)]
    fn progress_is_never_more_than_all(
        #[case] received: u64,
        #[case] total: u64,
        #[case] percent: u64,
    ) {
        assert_eq!(share(received, total), percent);
    }
}
