//! What the call shall see: a screen or a window is chosen, looked at here, and only then
//! shown to the others.

use dioxus::prelude::*;
use veyvox_call::{
    engine::{Shareable, View},
    session::Session,
};
use veyvox_protocol::media::Source;

use super::share_sheet::ShareSheet;
use crate::{
    calls::{Film, Fit, Phone, QualityControls, QualitySummary, use_call, use_phone},
    layers::{Above, Kind},
    layout::use_layout,
    parts::{Icon, shapes},
    texts::use_texts,
};

const TICK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";
/// What this client captures itself.
const PREVIEW: View = View {
    user_id: None,
    source: Source::Screen,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Screens,
    Windows,
}

/// What is looked at without being asked: what was shared last time, or the only screen
/// there is. Nobody else sees it yet.
fn usual<'a>(all: &'a [Shareable], last: Option<&str>) -> Option<&'a Shareable> {
    let last = last.and_then(|last| all.iter().find(|it| it.id == last));
    last.or_else(|| {
        let mut screens = all.iter().filter(|it| it.is_screen);
        let first = screens.next();
        first.filter(|_| screens.next().is_none())
    })
}

/// The windows that somebody looks for.
fn matching(all: &[Shareable], tab: Tab, wanted: &str) -> Vec<Shareable> {
    let wanted = wanted.trim().to_lowercase();
    let is_of_tab = |it: &&Shareable| match tab {
        Tab::Screens => it.is_screen,
        Tab::Windows => !it.is_screen && it.name.to_lowercase().contains(&wanted),
    };
    all.iter().filter(is_of_tab).cloned().collect()
}

fn stage(phone: &Phone, id: Option<String>) {
    phone.act(|session, now| session.stage_screen(id, now));
}

#[component]
pub(super) fn ShareScreen(onclose: Callback<()>) -> Element {
    if use_layout().is_pocket() {
        rsx! {
            ShareSheet { onclose }
        }
    } else {
        rsx! {
            Chooser { onclose }
        }
    }
}

#[component]
fn Chooser(onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    // Something was looked at, and is not any more although nobody closed it.
    let mut has_failed = use_signal(|| false);
    let mut was_staged = use_signal(|| false);
    use_hook(|| {
        phone.ask_for_devices();
        phone.ask_for_shareables();
    });
    // Whatever closes this, nothing is captured for nobody.
    use_drop(move || phone.act(Session::unstage_screen));

    let (staged, is_sharing, has_call) = use_call(|session: &Session| {
        (
            session.staged_screen().cloned(),
            session.is_sharing(),
            session.room().is_some(),
        )
    });
    let is_staged = staged.is_some();
    use_effect(use_reactive!(|(is_staged, is_sharing, has_call)| {
        if is_sharing || !has_call {
            onclose.call(());
        } else if is_staged {
            was_staged.set(true);
            has_failed.set(false);
        } else if *was_staged.peek() {
            was_staged.set(false);
            has_failed.set(true);
        }
    }));
    let has_pictures = use_memo(move || phone.picture_size(PREVIEW).is_some())() && is_staged;
    let start = use_callback(move |()| {
        let id = phone.session().peek().staged_screen().cloned().flatten();
        phone.set(|settings| settings.last_screen = id);
        phone.act(Session::start_sharing);
        onclose.call(());
    });
    let asks_system = phone.devices().read().system_asks;

    rsx! {
        Above { kind: Kind::Dialog, ondismiss: onclose,
            div { class: "fixed inset-0 z-[200] flex items-center justify-center animate-fade-in",
                div {
                    class: "absolute inset-0 bg-black/50",
                    onclick: move |_| onclose.call(()),
                }
                div {
                    role: "dialog",
                    "aria-modal": "true",
                    "aria-label": texts.get("voice:screenPicker.title"),
                    class: "relative w-[calc(100vw-4rem)] max-w-5xl h-[88vh] max-h-[680px] glass-modal rounded-xl animate-slide-up flex flex-col overflow-hidden",
                    div { class: "flex items-start justify-between gap-4 px-6 pt-5 pb-4 flex-shrink-0",
                        div { class: "min-w-0",
                            h2 { class: "text-xl font-bold text-txt-primary leading-tight",
                                {texts.get("voice:screenPicker.title")}
                            }
                            p { class: "text-[13px] text-txt-tertiary mt-0.5",
                                {texts.get("voice:screenPicker.subtitle")}
                            }
                        }
                        CloseButton { size: 20, onclick: onclose }
                    }
                    div { class: "flex-1 min-h-0 flex border-t border-tint/[0.06]",
                        if asks_system {
                            Asked { is_staged, has_pictures }
                        } else {
                            Listed { staged: staged.clone().flatten(), has_pictures, onstart: start }
                        }
                        div { class: "w-[320px] flex-shrink-0 min-h-0 overflow-y-auto scrollbar-thin border-l border-tint/[0.06] bg-well/20 px-5 py-4 flex flex-col gap-4",
                            if !asks_system {
                                Look { staged: staged.flatten(), is_staged, has_pictures }
                            }
                            QualityControls {}
                        }
                    }
                    div { class: "flex-shrink-0 flex items-center justify-between gap-4 px-6 py-3.5 border-t border-tint/[0.06]",
                        if has_failed() {
                            span { role: "alert", class: "min-w-0 text-[13px] text-txt-danger truncate",
                                {
                                    texts
                                        .get(
                                            if asks_system { "voice:screenPicker.cancelled" } else { "voice:screenPicker.captureFailed" },
                                        )
                                }
                            }
                        } else {
                            QualitySummary {}
                        }
                        div { class: "flex items-center gap-2 flex-shrink-0",
                            button {
                                r#type: "button",
                                class: "h-9 px-4 rounded-full text-sm font-medium text-txt-secondary hover:text-txt-primary hover:bg-tint/[0.06] transition-colors touch:min-h-10",
                                onclick: move |_| onclose.call(()),
                                {texts.get("common:actions.cancel")}
                            }
                            button {
                                r#type: "button",
                                disabled: !has_pictures,
                                class: "h-9 px-5 bg-accent-primary hover:bg-accent-primary-hover text-white text-sm font-semibold rounded-full transition-colors disabled:opacity-40 disabled:cursor-not-allowed touch:min-h-10",
                                onclick: move |_| {
                                    if has_pictures {
                                        start.call(());
                                    }
                                },
                                {texts.get("voice:screenPicker.start")}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn CloseButton(size: u32, onclick: Callback<()>) -> Element {
    let texts = use_texts();
    rsx! {
        button {
            r#type: "button",
            class: "text-txt-tertiary hover:text-txt-primary transition-colors p-1 -mr-1 flex-shrink-0 touch-hit",
            "aria-label": texts.get("common:actions.close"),
            onclick: move |_| onclick.call(()),
            Icon { shape: shapes::CLOSE, size }
        }
    }
}

/// What the others will see, as it moves.
#[component]
fn Look(
    #[props(!optional)] staged: Option<String>,
    is_staged: bool,
    has_pictures: bool,
) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let all = phone.shareables();
    let all = all.read();
    let all = all.as_deref().unwrap_or_default();
    let chosen = all.iter().find(|it| Some(&it.id) == staged.as_ref());
    let name = chosen.map(|it| name_of(it, all, &texts.get("voice:screenPicker.kind.monitor")));
    let (state, color) = if has_pictures {
        ("voice:screenPicker.stageReady", "text-txt-positive")
    } else {
        ("common:states.loading", "text-txt-tertiary")
    };
    if !is_staged {
        return rsx! {
            div { class: "w-full rounded-lg aspect-video bg-well/30 ring-1 ring-tint/[0.06] flex items-center justify-center px-4 text-center text-[13px] text-txt-tertiary",
                {texts.get("voice:screenPicker.stageIdle")}
            }
        };
    }
    rsx! {
        div {
            div { class: "theme-dark w-full rounded-lg overflow-hidden bg-black aspect-video ring-1 ring-tint/[0.08]",
                Film { view: PREVIEW, fit: Fit::Whole }
            }
            div { class: "mt-2.5 min-w-0",
                div { class: "text-[14px] font-semibold text-txt-primary truncate",
                    {name.unwrap_or_else(|| texts.get("voice:screenPicker.preview"))}
                }
                div { class: "text-[12px] {color}", {texts.get(state)} }
            }
        }
    }
}

/// Everything that can be shared, where this app may list it.
#[component]
fn Listed(
    #[props(!optional)] staged: Option<String>,
    has_pictures: bool,
    onstart: Callback<()>,
) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let mut tab = use_signal(|| Tab::Screens);
    let mut wanted = use_signal(String::new);
    let all = phone.shareables();
    // Something is looked at by itself once: whoever closed it does not want it back.
    let mut has_begun = use_signal(|| false);
    use_effect(move || {
        let all = all.read();
        let Some(all) = all.as_ref().filter(|_| !*has_begun.peek()) else {
            return;
        };
        has_begun.set(true);
        let session = phone.session();
        let last = session.peek().settings().last_screen.clone();
        if let Some(it) = usual(all, last.as_deref()) {
            if !it.is_screen {
                tab.set(Tab::Windows);
            }
            stage(&phone, Some(it.id.clone()));
        }
    });
    let all = all.read();
    let is_loading = all.is_none();
    let all = all.as_deref().unwrap_or_default();
    let shown = matching(all, tab(), &wanted.read());
    let count = |tab| matching(all, tab, &wanted.read()).len();
    let nothing = match tab() {
        Tab::Windows if !wanted.read().trim().is_empty() => "voice:screenPicker.noWindowsMatch",
        Tab::Windows => "voice:screenPicker.noWindows",
        Tab::Screens => "voice:screenPicker.noScreens",
    };
    rsx! {
        div { class: "flex-1 min-w-0 min-h-0 flex flex-col",
            div { class: "flex items-center justify-between gap-3 px-6 pt-4 pb-3 flex-shrink-0",
                div { class: "flex items-center gap-1 p-1 rounded-full bg-tint/[0.04] ring-1 ring-tint/[0.06]",
                    TabButton {
                        label: texts.get("voice:screenPicker.tabs.screens"),
                        count: count(Tab::Screens),
                        is_on: tab() == Tab::Screens,
                        onclick: move |()| tab.set(Tab::Screens),
                    }
                    TabButton {
                        label: texts.get("voice:screenPicker.tabs.windows"),
                        count: count(Tab::Windows),
                        is_on: tab() == Tab::Windows,
                        onclick: move |()| tab.set(Tab::Windows),
                    }
                }
                if tab() == Tab::Windows {
                    input {
                        r#type: "text",
                        class: "input-search w-64 max-w-[45%]",
                        autofocus: true,
                        placeholder: texts.get("voice:screenPicker.searchWindows"),
                        value: "{wanted}",
                        oninput: move |event| wanted.set(event.value()),
                    }
                }
            }
            div { class: "flex-1 min-h-0 overflow-y-auto scrollbar-thin px-6 pt-1 pb-5",
                if is_loading {
                    div { class: "h-full flex items-center justify-center text-txt-tertiary text-sm",
                        {texts.get("voice:screenPicker.loadingSources")}
                    }
                } else if shown.is_empty() {
                    div { class: "h-full flex flex-col items-center justify-center gap-3 px-6 text-center",
                        div { class: "text-txt-tertiary text-sm", {texts.get(nothing)} }
                        if all.is_empty() {
                            // The system says so, too, when it does not let this app look.
                            if cfg!(target_os = "macos") {
                                p { class: "text-[13px] text-txt-tertiary max-w-sm",
                                    {texts.get("voice:screenPicker.permissionHintMac")}
                                }
                            }
                            button {
                                r#type: "button",
                                class: "px-4 py-2 rounded-full glass text-txt-primary hover:bg-tint/[0.08] text-[13px] font-medium transition-colors touch:min-h-10",
                                onclick: move |_| {
                                    has_begun.set(false);
                                    phone.ask_for_shareables();
                                },
                                {texts.get("voice:screenPicker.retrySources")}
                            }
                        }
                    }
                } else {
                    div {
                        class: "grid gap-4 grid-cols-2",
                        class: if tab() == Tab::Windows { "desktop:grid-cols-3" },
                        for it in shown {
                            Card {
                                key: "{it.id}",
                                name: name_of(&it, all, &texts.get("voice:screenPicker.kind.monitor")),
                                is_chosen: Some(&it.id) == staged.as_ref(),
                                onclick: {
                                    let id = it.id.clone();
                                    move |()| {
                                        let session = phone.session();
                                        let is_staged = session.peek().staged_screen()
                                            == Some(&Some(id.clone()));
                                        if !is_staged {
                                            stage(&phone, Some(id.clone()));
                                        }
                                    }
                                },
                                ondouble: move |()| {
                                    if has_pictures {
                                        onstart.call(());
                                    }
                                },
                                it,
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Screens have no names of their own.
fn name_of(it: &Shareable, all: &[Shareable], screen: &str) -> String {
    if !it.name.is_empty() {
        return it.name.clone();
    }
    let mut screens = all.iter().filter(|it| it.is_screen);
    let number = screens.position(|other| other.id == it.id).unwrap_or(0) + 1;
    format!("{screen} {number}")
}

#[component]
fn TabButton(label: String, count: usize, is_on: bool, onclick: Callback<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            "aria-pressed": "{is_on}",
            class: "flex items-baseline px-3.5 py-1.5 text-sm font-medium rounded-full transition-colors touch:min-h-10",
            class: if is_on { "bg-tint/[0.1] text-txt-primary" } else { "text-txt-tertiary hover:text-txt-primary" },
            onclick: move |_| onclick.call(()),
            {label}
            if count > 0 {
                span { class: "ml-2 text-xs text-txt-tertiary", "{count}" }
            }
        }
    }
}

#[component]
fn Card(
    it: Shareable,
    name: String,
    is_chosen: bool,
    onclick: Callback<()>,
    ondouble: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            "aria-pressed": "{is_chosen}",
            class: "group flex flex-col rounded-lg text-left cursor-pointer",
            onclick: move |_| onclick.call(()),
            ondoubleclick: move |_| ondouble.call(()),
            div {
                class: "relative w-full aspect-video rounded-lg bg-black/40 overflow-hidden ring-2 transition-shadow",
                class: if is_chosen { "ring-accent-primary" } else { "ring-tint/[0.06] group-hover:ring-tint/25" },
                if let Some(thumbnail) = it.thumbnail {
                    img {
                        class: "w-full h-full object-contain",
                        src: thumbnail,
                        alt: name.clone(),
                    }
                }
                if is_chosen {
                    div { class: "absolute top-2 right-2 w-5 h-5 rounded-full bg-accent-primary flex items-center justify-center text-white",
                        Icon { shape: TICK, size: 12 }
                    }
                }
            }
            div { class: "w-full flex items-center gap-2 px-0.5 pt-2 min-w-0",
                if let Some(icon) = it.icon {
                    img { class: "w-4 h-4 flex-shrink-0", src: icon, alt: "" }
                }
                span {
                    class: "text-[13px] truncate",
                    class: if is_chosen { "font-medium text-txt-primary" } else { "text-txt-secondary group-hover:text-txt-primary" },
                    {name}
                }
            }
        }
    }
}

/// The system asks what to share: it is not listed here.
#[component]
fn Asked(is_staged: bool, has_pictures: bool) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let choose = move |_| stage(&phone, None);
    rsx! {
        div { class: "relative flex-1 min-w-0 min-h-0 flex flex-col px-6 py-5",
            div { class: "theme-dark relative flex-1 min-h-0 rounded-xl overflow-hidden bg-surface-base ring-1 ring-tint/[0.06]",
                div { class: "absolute inset-0 pointer-events-none bg-[radial-gradient(ellipse_at_50%_40%,rgba(255,255,255,0.05),transparent_60%)]" }
                div { class: "absolute inset-0 pointer-events-none bg-[radial-gradient(ellipse_at_50%_110%,rgba(140,130,255,0.12),transparent_55%)]" }
                if is_staged {
                    div {
                        class: "absolute inset-0",
                        class: if has_pictures { "bg-black/70" },
                        Film { view: PREVIEW, fit: Fit::Whole }
                    }
                }
                if has_pictures {
                    div { class: "absolute top-3 left-3 px-2 py-0.5 rounded-md bg-black/60 text-[10px] font-bold uppercase tracking-wide text-white/80",
                        {texts.get("voice:screenPicker.preview")}
                    }
                    div { class: "absolute inset-x-0 bottom-0 px-4 py-3 flex items-center justify-between gap-3 bg-gradient-to-t from-black/70 via-black/30 to-transparent",
                        div { class: "text-[11px] font-semibold uppercase tracking-wider text-accent-mint truncate min-w-0",
                            {texts.get("voice:screenPicker.stageReady")}
                        }
                        button {
                            r#type: "button",
                            class: "flex-shrink-0 px-3 py-1.5 rounded-full glass text-txt-primary hover:bg-tint/[0.08] text-[13px] font-medium transition-colors touch:min-h-10",
                            onclick: choose,
                            {texts.get("voice:screenPicker.chooseAgain")}
                        }
                    }
                } else {
                    div { class: "relative h-full flex flex-col items-center justify-center text-center gap-4 px-6",
                        Monitor {}
                        div {
                            div { class: "text-[11px] font-semibold uppercase tracking-wider text-txt-tertiary",
                                {texts.get("voice:screenPicker.stageIdle")}
                            }
                            div { class: "text-[17px] font-bold text-txt-primary mt-1",
                                {texts.get("voice:screenPicker.chooseTitle")}
                            }
                            div { class: "text-[13px] text-txt-tertiary max-w-md mt-1",
                                {texts.get("voice:screenPicker.chooseHintSystem")}
                            }
                        }
                        button {
                            r#type: "button",
                            disabled: is_staged,
                            class: "px-5 py-2.5 rounded-full bg-accent-primary hover:bg-accent-primary-hover text-white text-sm font-semibold transition-colors shadow-lg shadow-accent-primary/20 disabled:opacity-40 disabled:cursor-not-allowed touch:min-h-10",
                            onclick: choose,
                            {texts.get("voice:screenPicker.choose")}
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Monitor() -> Element {
    rsx! {
        svg {
            width: "112",
            height: "88",
            view_box: "0 0 112 88",
            fill: "none",
            "aria-hidden": "true",
            rect {
                x: "4",
                y: "4",
                width: "104",
                height: "66",
                rx: "8",
                stroke: "rgba(255,255,255,0.22)",
                stroke_width: "2",
                fill: "rgba(255,255,255,0.03)",
            }
            rect {
                x: "10",
                y: "10",
                width: "92",
                height: "54",
                rx: "4",
                fill: "rgba(140,130,255,0.2)",
            }
            path {
                d: "M46 78h20M56 70v8",
                stroke: "rgba(255,255,255,0.22)",
                stroke_width: "2",
                stroke_linecap: "round",
            }
            path {
                d: "M40 84h32",
                stroke: "rgba(255,255,255,0.16)",
                stroke_width: "2",
                stroke_linecap: "round",
            }
            path { d: "M62 37l-10-6.5v13L62 37z", fill: "rgba(255,255,255,0.55)" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shareable(id: &str, name: &str, is_screen: bool) -> Shareable {
        Shareable {
            id: id.to_owned(),
            name: name.to_owned(),
            is_screen,
            thumbnail: None,
            icon: None,
        }
    }

    #[test]
    fn what_was_shared_last_is_looked_at_first() {
        let all = [
            shareable("s1", "", true),
            shareable("s2", "", true),
            shareable("w1", "Editor", false),
        ];

        assert_eq!(usual(&all, Some("w1")).unwrap().id, "w1");
        assert_eq!(usual(&all, Some("gone")), None);
        assert_eq!(usual(&all[1..], None).unwrap().id, "s2");
    }

    #[test]
    fn windows_are_found_by_any_part_of_their_title() {
        let all = [
            shareable("s1", "", true),
            shareable("w1", "Editor", false),
            shareable("w2", "Notes", false),
        ];

        let ids = |tab, wanted| {
            let found = matching(&all, tab, wanted);
            found.into_iter().map(|it| it.id).collect::<Vec<_>>()
        };
        assert_eq!(ids(Tab::Windows, " EDI "), ["w1"]);
        assert_eq!(ids(Tab::Windows, ""), ["w1", "w2"]);
        assert_eq!(ids(Tab::Screens, "edi"), ["s1"]);
    }

    #[test]
    fn screens_without_a_name_are_counted() {
        let all = [shareable("s1", "", true), shareable("s2", "", true)];

        assert_eq!(name_of(&all[1], &all, "Screen"), "Screen 2");
    }
}
