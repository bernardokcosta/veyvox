use std::{collections::BTreeMap, rc::Rc, time::Duration};

use dioxus::prelude::*;
use veyvox_client::time::sleep;
use veyvox_locale::Piece;

use super::page::Page;
use crate::{
    calls::use_choosing_keys,
    host::use_host,
    keys::{KeyAction, Keybind, Recording, bind, button_label, button_number, conflict, key_label},
    settings::{change, use_settings},
    system::{GlobalKeys, Portal},
    texts::use_texts,
    watched::use_watched,
};

/// Keys are let go one after the other, and still belong together.
const LAST_KEY: Duration = Duration::from_millis(300);

/// The keys for calls.
#[component]
pub(super) fn Keybinds() -> Element {
    let texts = use_texts();
    let host = use_host();
    let global = use_watched(|| host.global_keys());
    rsx! {
        Page { title: texts.get("settings:keybinds.title"),
            match global() {
                GlobalKeys::OfSystem { portal, keys } => rsx! {
                    OfSystem { portal, keys }
                },
                state => rsx! {
                    Trouble { state }
                    Own {}
                },
            }
        }
    }
}

/// Why keys do nothing while another window is in front.
#[component]
fn Trouble(state: GlobalKeys) -> Element {
    let texts = use_texts();
    let host = use_host();
    let (title, about) = match state {
        GlobalKeys::OnlyHere => {
            return rsx! {
                div { class: "text-xs text-txt-tertiary px-1", {texts.get("settings:keybinds.note.webOnly")} }
            };
        }
        GlobalKeys::Missing => ("settings:keybinds.hookError.title", None),
        GlobalKeys::Failed => (
            "settings:keybinds.hookError.title",
            Some("settings:keybinds.hookError.description"),
        ),
        GlobalKeys::NotAllowed => (
            "settings:keybinds.accessibility.title",
            Some("settings:keybinds.accessibility.description"),
        ),
        GlobalKeys::Ready | GlobalKeys::OfSystem { .. } => return rsx! {},
    };
    rsx! {
        div { class: "rounded-lg bg-accent-amber/10 border border-accent-amber/20 p-3.5",
            div { class: "text-sm text-txt-warning font-medium", {texts.get(title)} }
            if let Some(about) = about {
                div { class: "text-xs text-txt-warning/80 mt-1",
                    for piece in texts.pieces(about, &[]) {
                        match piece {
                            Piece::Text(text) => rsx! {
                                {text}
                            },
                            Piece::Tagged(_, text) => rsx! {
                                code { class: "bg-well/20 px-1 rounded", {text} }
                            },
                            Piece::Break => rsx! {
                                br {}
                            },
                        }
                    }
                }
            }
            if state == GlobalKeys::NotAllowed {
                button {
                    r#type: "button",
                    class: "mt-2 text-xs px-3 py-1.5 rounded bg-accent-amber/20 text-txt-warning hover:bg-accent-amber/30 transition-colors touch:min-h-10",
                    onclick: move |_| host.allow_keys(),
                    {texts.get("settings:keybinds.accessibility.grant")}
                }
            }
        }
    }
}

/// The keys that somebody chose in the settings of the system, to look at.
#[component]
fn OfSystem(portal: Portal, keys: BTreeMap<KeyAction, String>) -> Element {
    let texts = use_texts();
    let host = use_host();
    let asked = Rc::clone(&host);
    // Only opening this page asks the system for the first time. Whoever says no is asked
    // again only when they want it.
    use_effect(use_reactive!(|portal| {
        if portal == Portal::Idle {
            asked.allow_keys();
        }
    }));
    let state = match portal {
        Portal::Idle => "settings:keybinds.portal.idle",
        Portal::Pending => "settings:keybinds.portal.pending",
        Portal::Ready => "settings:keybinds.portal.ready",
        Portal::Unavailable => "settings:keybinds.portal.unavailable",
    };
    let assigned = |action| match keys.get(&action) {
        Some(keys) => texts.fill("settings:keybinds.portal.assigned", &[("shortcut", keys)]),
        None => texts.get("settings:keybinds.portal.notAssigned"),
    };
    rsx! {
        div {
            role: "status",
            class: "rounded-lg bg-surface-elevated p-3.5 text-sm text-txt-secondary",
            p { {texts.get("settings:keybinds.portal.description")} }
            p { class: "mt-2", {texts.get(state)} }
            if portal == Portal::Unavailable {
                button {
                    r#type: "button",
                    class: "mt-3 rounded px-3 py-1.5 bg-tint/[0.06] text-txt-primary hover:bg-tint/[0.1] touch:min-h-10",
                    onclick: move |_| host.allow_keys(),
                    {texts.get("settings:keybinds.portal.retry")}
                }
            }
        }
        div { class: "space-y-1.5",
            for action in KeyAction::ALL {
                div { key: "{action:?}", class: "rounded-lg bg-tint/[0.03] px-4 py-3",
                    div { class: "text-sm text-txt-primary", {texts.get(action.name())} }
                    div { class: "text-xs text-txt-tertiary mt-1", {assigned(action)} }
                }
            }
        }
    }
}

/// Keys that were chosen although they are for something else.
#[derive(Debug, Clone, PartialEq)]
struct Conflict {
    new: Keybind,
    other: KeyAction,
}

/// The keys that are kept on this device, to change.
#[component]
fn Own() -> Element {
    let texts = use_texts();
    let host = use_host();
    let settings = use_settings();
    let mut recorded = use_signal(|| None::<KeyAction>);
    let mut clash = use_signal(|| None::<Conflict>);
    use_choosing_keys(recorded().is_some());

    let keep = {
        let host = Rc::clone(&host);
        use_callback(move |keybind: Keybind| {
            change(&*host, settings, |settings| {
                bind(&mut settings.keybinds, keybind);
            });
        })
    };
    let finish = use_callback(move |keybind: Keybind| {
        recorded.set(None);
        let other = conflict(&settings.peek().keybinds, &keybind);
        match other {
            Some(other) => clash.set(Some(Conflict {
                new: keybind,
                other,
            })),
            None => keep.call(keybind),
        }
    });
    let forget = use_callback(move |action: KeyAction| {
        change(&*host, settings, |settings| {
            settings.keybinds.retain(|keybind| keybind.action != action);
        });
    });
    let label = |action| {
        let settings = settings.read();
        let mut keybinds = settings.keybinds.iter();
        keybinds
            .find(|keybind| keybind.action == action)
            .map(|keybind| keybind.label.clone())
    };
    rsx! {
        div {
            // A press on anything but the row ends the choice.
            onmousedown: move |_| recorded.set(None),
            div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5",
                {texts.get("settings:keybinds.section.voice")}
            }
            div { class: "space-y-1.5",
                for action in KeyAction::ALL {
                    Row {
                        key: "{action:?}",
                        action,
                        label: label(action),
                        is_recorded: recorded() == Some(action),
                        onrecord: move |is_on: bool| {
                            clash.set(None);
                            recorded.set(is_on.then_some(action));
                        },
                        ondone: finish,
                        onforget: move |()| forget.call(action),
                    }
                }
            }
        }
        if let Some(Conflict { new, other }) = clash() {
            Clash {
                keys: new.label.clone(),
                action: texts.get(other.name()),
                onconfirm: move |()| {
                    clash.set(None);
                    keep.call(new.clone());
                },
                onclose: move |()| clash.set(None),
            }
        }
    }
}

/// One thing with its keys, which become others by pressing them.
#[component]
fn Row(
    action: KeyAction,
    #[props(!optional)] label: Option<String>,
    is_recorded: bool,
    /// To begin choosing, or to leave everything as it was.
    onrecord: Callback<bool>,
    ondone: Callback<Keybind>,
    onforget: Callback<()>,
) -> Element {
    let texts = use_texts();
    let mut row = use_signal(|| None::<Rc<MountedData>>);
    let mut recording = use_signal(Recording::default);
    // How many keys went up or down. Another one means that it is not over yet.
    let mut turn = use_signal(|| 0_u32);

    let finish = move || {
        if let Some(keybind) = recording.peek().finish(action) {
            ondone.call(keybind);
        }
    };
    let press = move |event: KeyboardEvent| {
        if !is_recorded {
            return;
        }
        event.prevent_default();
        event.stop_propagation();
        if event.key() == Key::Named(NamedKey::Escape) {
            onrecord.call(false);
            return;
        }
        turn += 1;
        let code = event.code().to_string();
        let label = key_label(texts, &code, &event.key());
        recording.write().press(code, label);
    };
    let release = move |event: KeyboardEvent| async move {
        if !is_recorded {
            return;
        }
        event.prevent_default();
        event.stop_propagation();
        turn += 1;
        let now = turn();
        sleep(LAST_KEY).await;
        if turn() == now {
            finish();
        }
    };
    let click = move |event: MouseEvent| {
        if !is_recorded {
            return;
        }
        event.stop_propagation();
        if let Some(button) = event.trigger_button().and_then(button_number) {
            event.prevent_default();
            let label = button_label(texts, button);
            recording.write().click(button, label);
            finish();
        }
    };
    let begin = move |_| {
        recording.set(Recording::default());
        onrecord.call(true);
    };
    // Not with the click: after it, the button that was clicked gets the focus, and goes.
    use_effect(use_reactive!(|is_recorded| {
        let row = row.peek().clone().filter(|_| is_recorded);
        spawn(async move {
            if let Some(row) = row {
                // Fails only if it is gone already.
                let _ = row.set_focus(true).await;
            }
        });
    }));
    let pressed = recording.read().label();
    let quiet = "text-xs px-2.5 py-1 rounded text-txt-tertiary transition-colors touch:min-h-10";
    rsx! {
        div {
            // So that the keys arrive here.
            tabindex: "-1",
            class: "flex items-center justify-between px-4 py-3 rounded-lg transition-all outline-none",
            class: if is_recorded { "ring-2 ring-accent-mint bg-surface-elevated" } else { "bg-tint/[0.03] hover:bg-surface-elevated" },
            onmounted: move |event| row.set(Some(event.data())),
            onkeydown: press,
            onkeyup: release,
            onmousedown: click,
            div { class: "flex-1 min-w-0",
                div { class: "text-sm text-txt-primary", {texts.get(action.name())} }
                div { class: "text-xs text-txt-tertiary mt-0.5",
                    if is_recorded {
                        span { class: "text-accent-mint animate-pulse",
                            if pressed.is_empty() {
                                {texts.get("settings:keybinds.row.recordingPrompt")}
                            } else {
                                {pressed}
                            }
                        }
                    } else {
                        {label.clone().unwrap_or_else(|| texts.get("settings:keybinds.row.notBound"))}
                    }
                }
            }
            div { class: "flex items-center gap-1.5 ml-3",
                if is_recorded {
                    span { class: "text-[10px] text-txt-tertiary",
                        {texts.get("settings:keybinds.row.escToCancel")}
                    }
                } else {
                    button {
                        r#type: "button",
                        class: "{quiet} hover:text-txt-primary hover:bg-tint/[0.06]",
                        onclick: begin,
                        if label.is_some() {
                            {texts.get("common:actions.edit")}
                        } else {
                            {texts.get("settings:keybinds.row.record")}
                        }
                    }
                    if label.is_some() {
                        button {
                            r#type: "button",
                            class: "{quiet} hover:text-txt-danger hover:bg-txt-danger/10",
                            onclick: move |_| onforget.call(()),
                            {texts.get("common:actions.delete")}
                        }
                    }
                }
            }
        }
    }
}

/// Asks whether keys go from one thing to another.
#[component]
fn Clash(keys: String, action: String, onconfirm: Callback<()>, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let message = texts.pieces(
        "settings:keybinds.conflict.message",
        &[("combo", &keys), ("action", &action)],
    );
    rsx! {
        div { class: "rounded-lg bg-surface-elevated border border-tint/[0.06] p-3.5",
            div { class: "text-sm text-txt-primary",
                for piece in message {
                    match piece {
                        Piece::Text(text) => rsx! {
                            {text}
                        },
                        Piece::Tagged(_, text) => rsx! {
                            span { class: "font-medium", {text} }
                        },
                        Piece::Break => rsx! {
                            br {}
                        },
                    }
                }
            }
            div { class: "flex gap-2 mt-2.5",
                button {
                    r#type: "button",
                    class: "text-xs px-3 py-1.5 rounded bg-accent-mint/20 text-accent-mint hover:bg-accent-mint/30 transition-colors touch:min-h-10",
                    onclick: move |_| onconfirm.call(()),
                    {texts.get("settings:keybinds.conflict.overwrite")}
                }
                button {
                    r#type: "button",
                    class: "text-xs px-3 py-1.5 rounded bg-tint/[0.06] text-txt-secondary hover:bg-tint/[0.1] transition-colors touch:min-h-10",
                    onclick: move |_| onclose.call(()),
                    {texts.get("common:actions.cancel")}
                }
            }
        }
    }
}
