use dioxus::prelude::*;

/// A card in the middle of an empty window.
#[component]
pub(crate) fn Card(children: Element) -> Element {
    rsx! {
        div {
            class: "overflow-y-auto flex flex-col items-center bg-surface-base relative",
            style: "height:calc(100% - var(--keyboard))",
            div { class: "absolute inset-0 bg-[radial-gradient(ellipse_at_top,rgb(var(--accent-primary)/0.06)_0%,transparent_50%)]" }
            div { class: "my-auto flex-shrink-0 w-full max-w-[480px] bg-surface-card rounded-md p-8 shadow-elevation-high relative z-10",
                {children}
            }
        }
    }
}

/// What a card is about.
#[component]
pub(super) fn Heading(title: String, subtitle: String) -> Element {
    rsx! {
        div { class: "text-center mb-6",
            h1 { class: "text-2xl font-bold text-txt-primary", {title} }
            if !subtitle.is_empty() {
                p { class: "text-txt-tertiary mt-1", {subtitle} }
            }
        }
    }
}

/// A line to fill in, under its name.
#[component]
pub(super) fn Field(
    label: String,
    text: Signal<String>,
    #[props(default)] is_secret: bool,
    /// Whether the form cannot do without it.
    #[props(default = true)]
    is_needed: bool,
    /// Whether to begin here.
    #[props(default)]
    is_first: bool,
    #[props(default)] placeholder: String,
    /// The enter key was pressed.
    onenter: EventHandler<()>,
    #[props(default)] children: Element,
) -> Element {
    rsx! {
        div { class: "mb-5",
            label { class: "block text-xs font-bold text-txt-secondary uppercase mb-2",
                "{label} "
                if is_needed {
                    span { class: "text-txt-danger", "*" }
                }
            }
            input {
                class: "input-standard w-full py-2.5",
                r#type: if is_secret { "password" } else { "text" },
                "aria-label": label,
                value: "{text}",
                placeholder,
                oninput: move |event| text.set(event.value()),
                onkeydown: move |event| {
                    if event.key() == Key::Named(NamedKey::Enter) && !event.is_composing() {
                        onenter.call(());
                    }
                },
                onmounted: move |event| async move {
                    if is_first && let Err(error) = event.set_focus(true).await {
                        tracing::debug!(%error, "cannot begin in a field");
                    }
                },
            }
            {children}
        }
    }
}

/// The one thing to do in a card.
#[component]
pub(super) fn MainButton(text: String, is_off: bool, onclick: EventHandler<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            disabled: is_off,
            class: "w-full py-2.5 bg-accent-primary hover:bg-accent-primary/80 text-white font-medium rounded transition-colors disabled:opacity-50 disabled:cursor-not-allowed touch:min-h-10",
            onclick: move |_| {
                if !is_off {
                    onclick.call(());
                }
            },
            {text}
        }
    }
}

/// A sentence of which a part leads somewhere.
#[component]
pub(super) fn Sentence(
    pieces: Vec<veyvox_locale::Piece>,
    #[props(default)] title: String,
    onclick: EventHandler<()>,
) -> Element {
    use veyvox_locale::Piece;

    rsx! {
        p { class: "mt-3 text-sm text-txt-tertiary",
            for piece in pieces {
                match piece {
                    Piece::Text(text) => rsx! {
                        {text}
                    },
                    Piece::Tagged(_, text) => rsx! {
                        button {
                            r#type: "button",
                            class: "text-accent-primary hover:underline",
                            title: "{title}",
                            onclick: move |_| onclick.call(()),
                            {text}
                        }
                    },
                    Piece::Break => rsx! {
                        br {}
                    },
                }
            }
        }
    }
}

/// Counts down the seconds the server asked to be left alone.
pub(super) fn use_countdown() -> Signal<u64> {
    let mut left = use_signal(|| 0_u64);
    use_future(move || async move {
        loop {
            veyvox_client::time::sleep(std::time::Duration::from_secs(1)).await;
            if *left.peek() > 0 {
                left -= 1;
            }
        }
    });
    left
}
