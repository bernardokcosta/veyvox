//! What shows when the app does not work: why, and everything that may help.

use std::rc::Rc;

use dioxus::prelude::*;
use tokio::sync::watch;
use veyvox_locale::Catalog;

use crate::{
    STYLE,
    system::{UpdateState, UpdateWay},
    texts::{Texts, use_texts},
    watched::use_watched,
};

/// Why the app does not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// The server does not answer.
    NoServer,
    /// The app failed, and did so again after a new start.
    Crashed,
    /// The window did not answer any more.
    Stuck,
    /// The app was started some times and was never there for a while.
    NotStarted,
}

impl Trouble {
    const ALL: [Self; 4] = [Self::NoServer, Self::Crashed, Self::Stuck, Self::NotStarted];

    /// Its name for whoever helps, as it was before the app was written in Rust.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoServer => "load-failed",
            Self::Crashed => "render-gone",
            Self::Stuck => "unresponsive",
            Self::NotStarted => "renderer-stalled",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|it| it.code() == code)
    }

    /// What to say about it. A new version is the best that can happen to an app that does
    /// not work.
    fn hint(self, way: Option<UpdateWay>, state: &UpdateState) -> &'static str {
        if way == Some(UpdateWay::Elsewhere) {
            return "native:recovery.hintExternal";
        }
        let hints = match self {
            Self::NoServer => return "native:recovery.hintLoadFailed",
            Self::Crashed | Self::Stuck => [
                "native:recovery.hintCrashReady",
                "native:recovery.hintCrashManual",
                "native:recovery.hintCrashDownloading",
                "native:recovery.hintCrash",
            ],
            Self::NotStarted => [
                "native:recovery.hintStalledReady",
                "native:recovery.hintStalledManual",
                "native:recovery.hintStalledDownloading",
                "native:recovery.hintStalled",
            ],
        };
        let [ready, by_hand, loading, nothing] = hints;
        match state {
            UpdateState::Ready { .. } => ready,
            UpdateState::Available { .. } => by_hand,
            UpdateState::Loading { .. } => loading,
            _ => nothing,
        }
    }
}

/// What is known about the app that does not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// Why it does not.
    pub trouble: Trouble,
    /// More about it, in English, for whoever helps. Nothing about anybody.
    pub detail: String,
    /// The version of the app.
    pub version: String,
    /// How new versions get here.
    pub way: Option<UpdateWay>,
}

/// Something that may help.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Remedy {
    /// To try the same again.
    Reload,
    /// To install the version that is ready.
    Install,
    /// To look for a new version.
    Check,
    /// To go to another server.
    ChangeServer,
    /// To see where new versions are.
    OpenReleases,
    /// To copy this, for whoever helps.
    Copy(String),
    /// To give up.
    Quit,
}

/// What [`Recovery`] needs of the computer. Much less than the app: that does not work.
pub trait Rescuer {
    /// What is wrong.
    fn facts(&self) -> Facts;
    /// The words to say it in.
    fn catalog(&self) -> Catalog;
    /// How far an update is, now and from now on.
    fn updates(&self) -> watch::Receiver<UpdateState>;
    /// Why the last try to get a new version failed.
    fn update_trouble(&self) -> Option<String>;
    /// Does what somebody chose.
    fn help(&self, remedy: Remedy);
}

/// A window with nothing but this. Needs an [`Rc<dyn Rescuer>`](Rescuer) as context.
#[component]
pub fn Recovery() -> Element {
    let rescuer: Rc<dyn Rescuer> = use_context();
    let catalog = use_signal(|| rescuer.catalog());
    use_context_provider(|| Texts(catalog));
    let state = use_watched(|| rescuer.updates());
    let facts = use_hook(|| rescuer.facts());
    let state = state.read().clone();
    let update_trouble = rescuer.update_trouble();
    let language = catalog.read().language();
    let reload = Rc::clone(&rescuer);
    rsx! {
        style { {STYLE} }
        div {
            class: "font-sans text-txt-primary outline-none",
            tabindex: "-1",
            lang: language.code(),
            dir: if language.is_rtl() { "rtl" } else { "ltr" },
            "data-theme": "dark",
            "data-viewport": "desktop",
            style: "--interface-scale:1;--titlebar-inset:0px;position:fixed;inset:0;overflow:hidden",
            onmounted: move |event| async move {
                // So that the keys arrive here.
                if let Err(error) = event.set_focus(true).await {
                    tracing::debug!(%error, "keys do nothing");
                }
            },
            onkeydown: move |event| {
                let modifiers = event.modifiers();
                if (modifiers.ctrl() || modifiers.meta())
                    && matches!(event.key(), Key::Character(key) if key.eq_ignore_ascii_case("r"))
                {
                    event.prevent_default();
                    reload.help(Remedy::Reload);
                }
            },
            RecoveryCard {
                facts,
                state,
                update_trouble,
                can_quit: true,
                onhelp: move |remedy| rescuer.help(remedy),
            }
        }
    }
}

/// Says what is wrong and offers what may help.
#[component]
pub(crate) fn RecoveryCard(
    facts: Facts,
    state: UpdateState,
    update_trouble: Option<String>,
    /// Whether the window is here only for this.
    #[props(default)]
    can_quit: bool,
    onhelp: EventHandler<Remedy>,
) -> Element {
    const PLAIN: &str = "w-full px-4 py-2.5 text-sm text-txt-primary bg-tint/[0.08] hover:bg-tint/[0.12] rounded-md transition-colors disabled:opacity-50 disabled:cursor-default";
    let texts = use_texts();
    let mut is_open = use_signal(|| false);
    let hint = texts.get(facts.trouble.hint(facts.way, &state));
    let diagnosis = diagnosis(texts, &facts, &state, update_trouble.as_deref());
    let copied = diagnosis.clone();
    let check = Check::of(facts.way, &state);
    let result = match state {
        UpdateState::Newest => Some(("text-accent-mint", "native:recovery.upToDate")),
        UpdateState::Failed { .. } => Some(("text-accent-amber", "native:recovery.checkFailed")),
        _ => None,
    };
    rsx! {
        div { class: "h-full overflow-y-auto flex flex-col items-center p-8 bg-surface-base",
            div { class: "my-auto flex-shrink-0 w-full max-w-[480px] bg-surface-card rounded-md p-8 shadow-elevation-high",
                h1 { class: "text-xl font-bold text-txt-primary mb-2", {texts.get("native:recovery.title")} }
                p { class: "text-sm text-txt-secondary leading-normal mb-6", role: "status", {hint} }
                div { class: "flex flex-col gap-2",
                    button {
                        r#type: "button",
                        class: "w-full px-4 py-2.5 text-sm text-white bg-accent-primary hover:bg-accent-primary/80 rounded-md transition-colors",
                        onclick: move |_| onhelp.call(Remedy::Reload),
                        {texts.get("native:recovery.reload")}
                    }
                    if matches!(state, UpdateState::Ready { .. }) {
                        button {
                            r#type: "button",
                            class: PLAIN,
                            onclick: move |_| onhelp.call(Remedy::Install),
                            {texts.get("native:recovery.restartToInstall")}
                        }
                    }
                    if let Some(check) = check {
                        button {
                            r#type: "button",
                            class: PLAIN,
                            disabled: !check.is_possible,
                            onclick: move |_| {
                                if check.is_possible {
                                    onhelp.call(Remedy::Check);
                                }
                            },
                            {texts.get(check.key)}
                        }
                    }
                    if let Some((color, key)) = result {
                        p { class: "text-[13px] {color}", role: "status", {texts.get(key)} }
                    }
                    button {
                        r#type: "button",
                        class: PLAIN,
                        onclick: move |_| onhelp.call(Remedy::ChangeServer),
                        {texts.get("native:recovery.changeInstance")}
                    }
                    if let Some(label) = releases(texts, &state) {
                        button {
                            r#type: "button",
                            class: PLAIN,
                            onclick: move |_| onhelp.call(Remedy::OpenReleases),
                            {label}
                        }
                    }
                }
                div { class: "h-px bg-tint/[0.06] my-5" }
                div { class: "flex items-center justify-between",
                    button {
                        r#type: "button",
                        class: "py-1 text-[13px] text-txt-secondary hover:text-txt-primary transition-colors",
                        "aria-expanded": "{is_open}",
                        onclick: move |_| is_open.toggle(),
                        {texts.get("native:recovery.diagnostics")}
                    }
                    button {
                        r#type: "button",
                        class: "py-1 text-[13px] text-txt-secondary hover:text-txt-primary transition-colors",
                        onclick: move |_| onhelp.call(Remedy::Copy(copied.clone())),
                        {texts.get("common:actions.copy")}
                    }
                }
                if is_open() {
                    div {
                        class: "mt-2 p-3 bg-black/30 rounded text-xs text-txt-secondary font-mono whitespace-pre-wrap break-words select-text",
                        {diagnosis}
                    }
                }
                if can_quit {
                    button {
                        r#type: "button",
                        class: "w-full mt-2 py-1.5 text-[13px] text-txt-secondary hover:text-txt-primary transition-colors",
                        onclick: move |_| onhelp.call(Remedy::Quit),
                        {texts.get("native:recovery.quit")}
                    }
                }
            }
        }
    }
}

/// The button that looks for a new version, which also says how far that is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Check {
    key: &'static str,
    is_possible: bool,
}

impl Check {
    /// `None` where it is not for the app to look.
    fn of(way: Option<UpdateWay>, state: &UpdateState) -> Option<Self> {
        way.filter(|way| *way != UpdateWay::Elsewhere)?;
        let (key, is_possible) = match state {
            UpdateState::Checking => ("native:recovery.checking", false),
            UpdateState::Loading { .. } => ("native:recovery.downloading", false),
            UpdateState::Ready { .. } => ("native:recovery.updateReady", false),
            UpdateState::Available { .. } => ("native:recovery.updateAvailable", false),
            UpdateState::Unknown | UpdateState::Newest | UpdateState::Failed { .. } => {
                ("native:recovery.checkForUpdates", true)
            }
        };
        Some(Self { key, is_possible })
    }
}

/// What the button to the releases says. There is none while the app can do it itself.
fn releases(texts: Texts, state: &UpdateState) -> Option<String> {
    match state {
        UpdateState::Available { version } => {
            Some(texts.fill("native:recovery.downloadVersion", &[("version", version)]))
        }
        UpdateState::Failed { .. } => Some(texts.get("native:recovery.openReleases")),
        _ => None,
    }
}

/// Everything there is to know for whoever helps, in lines.
fn diagnosis(
    texts: Texts,
    facts: &Facts,
    state: &UpdateState,
    update_trouble: Option<&str>,
) -> String {
    let mut lines = vec![
        texts.fill(
            "native:recovery.diagnosticVersion",
            &[("value", &facts.version)],
        ),
        texts.fill(
            "native:recovery.diagnosticReason",
            &[("code", &facts.trouble.code()), ("detail", &facts.detail)],
        ),
    ];
    if let UpdateState::Available { version }
    | UpdateState::Loading { version, .. }
    | UpdateState::Ready { version }
    | UpdateState::Failed {
        version: Some(version),
    } = state
    {
        lines.push(texts.fill("native:recovery.diagnosticUpdate", &[("value", version)]));
    }
    if let Some(message) = update_trouble {
        lines.push(texts.fill(
            "native:recovery.diagnosticLastError",
            &[("message", &message)],
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const OWN: Option<UpdateWay> = Some(UpdateWay::Own);

    fn ready() -> UpdateState {
        UpdateState::Ready {
            version: "2.0.0".to_owned(),
        }
    }

    fn available() -> UpdateState {
        UpdateState::Available {
            version: "2.0.0".to_owned(),
        }
    }

    #[test]
    fn every_trouble_is_known_by_its_name() {
        for trouble in Trouble::ALL {
            assert_eq!(Trouble::from_code(trouble.code()), Some(trouble));
        }
        assert_eq!(Trouble::from_code("else"), None);
    }

    #[rstest]
    #[case(Trouble::NoServer, OWN, ready(), "hintLoadFailed")]
    #[case(Trouble::Crashed, OWN, ready(), "hintCrashReady")]
    #[case(Trouble::Stuck, OWN, UpdateState::Unknown, "hintCrash")]
    #[case(
        Trouble::Crashed,
        Some(UpdateWay::ByHand),
        available(),
        "hintCrashManual"
    )]
    #[case(Trouble::NotStarted, OWN, UpdateState::Newest, "hintStalled")]
    #[case(Trouble::NotStarted, OWN, ready(), "hintStalledReady")]
    #[case(
        Trouble::Crashed,
        Some(UpdateWay::Elsewhere),
        UpdateState::Unknown,
        "hintExternal"
    )]
    fn it_says_what_may_help_most(
        #[case] trouble: Trouble,
        #[case] way: Option<UpdateWay>,
        #[case] state: UpdateState,
        #[case] expected: &str,
    ) {
        let hint = trouble.hint(way, &state);
        assert_eq!(hint, format!("native:recovery.{expected}"));
    }

    #[test]
    fn nobody_can_look_twice_or_for_somebody_else() {
        let is_possible = |state| Check::of(OWN, &state).map(|check| check.is_possible);
        assert_eq!(is_possible(UpdateState::Unknown), Some(true));
        let failed = UpdateState::Failed { version: None };
        assert_eq!(is_possible(failed), Some(true));
        assert_eq!(is_possible(UpdateState::Checking), Some(false));
        assert_eq!(is_possible(ready()), Some(false));

        let elsewhere = Some(UpdateWay::Elsewhere);
        assert_eq!(Check::of(elsewhere, &UpdateState::Unknown), None);
        assert_eq!(Check::of(None, &UpdateState::Unknown), None);
    }
}
