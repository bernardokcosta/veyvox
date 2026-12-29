//! Making room by itself when the disk is nearly full.

use dioxus::prelude::*;
use veyvox_locale::DateStyle;
use veyvox_protocol::admin::{ChangeInstance, CleanupSettings, DiskRun, DiskStage, DiskStatus};

use super::super::{
    decided::Decided,
    parts::{ActButton, BOX, Line, Look, whole},
};
use crate::{
    account::use_api,
    parts::{Toggle, Tone, use_toasts},
    texts::{Texts, use_texts},
};

const MIN_THRESHOLD: u32 = 50;
const MAX_THRESHOLD: u32 = 99;
const MIN_TARGET: u32 = 10;
/// How far below its start a cleanup has to get at least.
const GAP: u32 = 5;
const MIN_AGE: u32 = 1;
const MAX_AGE: u32 = 3650;
/// Where the bar has its mark until the server says it.
const USUAL_THRESHOLD: u32 = 90;

/// The three numbers, as somebody types them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Draft {
    threshold: String,
    target: String,
    age: String,
}

/// The first of them that the server would refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    Threshold,
    /// With the highest that works.
    Target(u32),
    Age,
}

impl Draft {
    fn of(settings: CleanupSettings) -> Self {
        Self {
            threshold: settings.threshold.to_string(),
            target: settings.target.to_string(),
            age: settings.min_age_days.to_string(),
        }
    }

    fn checked(&self) -> Result<ChangeInstance, Refused> {
        let within = |text: &str, least: u32, most: u32| {
            whole(text).filter(|value| (least..=most).contains(value))
        };
        let threshold =
            within(&self.threshold, MIN_THRESHOLD, MAX_THRESHOLD).ok_or(Refused::Threshold)?;
        let highest = threshold - GAP;
        let target = within(&self.target, MIN_TARGET, highest).ok_or(Refused::Target(highest))?;
        let age = within(&self.age, MIN_AGE, MAX_AGE).ok_or(Refused::Age)?;
        Ok(ChangeInstance {
            disk_cleanup_threshold_percent: Some(f64::from(threshold)),
            disk_cleanup_target_percent: Some(f64::from(target)),
            disk_cleanup_min_age_days: Some(f64::from(age)),
            ..ChangeInstance::default()
        })
    }
}

fn why(texts: Texts, refused: Refused) -> String {
    let (key, least, most) = match refused {
        Refused::Threshold => (
            "admin:storage.diskCleanup.problemThreshold",
            MIN_THRESHOLD,
            MAX_THRESHOLD,
        ),
        Refused::Target(highest) => (
            "admin:storage.diskCleanup.problemTarget",
            MIN_TARGET,
            highest,
        ),
        Refused::Age => ("admin:storage.diskCleanup.problemAge", MIN_AGE, MAX_AGE),
    };
    texts.fill(key, &[("min", &least), ("max", &most)])
}

#[component]
pub(super) fn Disk(decided: Decided, settings: CleanupSettings) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let account = use_api();
    let mut status = use_signal(|| None::<DiskStatus>);
    let mut draft = use_signal(|| Draft::of(settings));
    let mut is_saving = use_signal(|| false);
    let mut is_switching = use_signal(|| false);
    let mut is_checking = use_signal(|| false);
    let mut had_room = use_signal(|| false);
    let look = move || async move {
        let api = account.peek().clone();
        let answer = match api {
            Some(api) => api.disk_status().await.ok(),
            None => None,
        };
        status.set(answer);
    };
    use_future(look);
    use_effect(use_reactive!(|settings| draft.set(Draft::of(settings))));

    let checked = draft.read().checked();
    let is_changed = *draft.read() != Draft::of(settings);
    let switch = move |enabled| {
        is_switching.set(true);
        spawn(async move {
            let change = ChangeInstance {
                disk_cleanup_enabled: Some(enabled),
                ..ChangeInstance::default()
            };
            match decided.change(change).await {
                Ok(_) => look().await,
                Err(failure) => toasts.warn(texts.failure(&failure)),
            }
            is_switching.set(false);
        });
    };
    let save = move |()| {
        let Ok(change) = draft.peek().checked() else {
            return;
        };
        is_saving.set(true);
        spawn(async move {
            match decided.change(change).await {
                Ok(_) => {
                    toasts.show(Tone::Success, texts.get("admin:storage.diskCleanup.saved"));
                    look().await;
                }
                Err(failure) => toasts.warn(texts.failure(&failure)),
            }
            is_saving.set(false);
        });
    };
    let check = move |()| {
        let Some(api) = account.peek().clone() else {
            return;
        };
        is_checking.set(true);
        had_room.set(false);
        spawn(async move {
            match api.sweep_disk().await {
                Ok(sweep) => {
                    had_room.set(sweep.run.is_none());
                    status.set(Some(sweep.status));
                }
                Err(failure) => toasts.warn(texts.failure(&failure)),
            }
            is_checking.set(false);
        });
    };
    let enable = texts.get("admin:storage.diskCleanup.enable");
    let percent = "%".to_owned();
    let days = texts.get("admin:storage.diskCleanup.days");
    rsx! {
        div {
            div { class: "text-xs font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5",
                {texts.get("admin:storage.diskCleanup.label")}
            }
            div { class: "{BOX} space-y-3",
                div { class: "flex items-start justify-between gap-4",
                    div { class: "flex-1 min-w-0",
                        div { class: "text-sm text-txt-primary", {enable.clone()} }
                        div { class: "text-xs text-txt-tertiary mt-0.5",
                            {texts.get("admin:storage.diskCleanup.enableHint")}
                        }
                    }
                    Toggle {
                        is_on: settings.enabled,
                        is_off_limits: is_switching(),
                        name: enable,
                        onchange: switch,
                    }
                }
                if settings.enabled {
                    div { class: "p-2 rounded text-xs bg-accent-amber/10 border border-accent-amber/30 text-accent-amber",
                        {texts.fill("admin:storage.diskCleanup.warning", &[("days", &settings.min_age_days)])}
                    }
                }
                Usage { status: status() }
                div { class: "grid grid-cols-3 gap-3 pt-3 border-t border-tint/[0.04]",
                    Number {
                        name: texts.get("admin:storage.diskCleanup.threshold"),
                        value: draft.read().threshold.clone(),
                        unit: percent.clone(),
                        is_wrong: checked == Err(Refused::Threshold),
                        onchange: move |text| draft.write().threshold = text,
                    }
                    Number {
                        name: texts.get("admin:storage.diskCleanup.target"),
                        value: draft.read().target.clone(),
                        unit: percent,
                        is_wrong: matches!(checked, Err(Refused::Target(_))),
                        onchange: move |text| draft.write().target = text,
                    }
                    Number {
                        name: texts.get("admin:storage.diskCleanup.minAge"),
                        value: draft.read().age.clone(),
                        unit: days,
                        is_wrong: checked == Err(Refused::Age),
                        onchange: move |text| draft.write().age = text,
                    }
                }
                if let Err(refused) = &checked {
                    div { role: "alert", class: "text-xs text-txt-danger", {why(texts, *refused)} }
                }
                div { class: "flex flex-wrap items-center gap-2",
                    ActButton {
                        look: Look::Main,
                        text: texts.get(if is_saving() { "common:states.saving" } else { "common:actions.save" }),
                        is_off_limits: !is_changed || is_saving() || checked.is_err(),
                        onclick: save,
                    }
                    ActButton {
                        look: Look::Quiet,
                        text: texts.get(
                            if is_checking() {
                                "admin:storage.diskCleanup.checking"
                            } else {
                                "admin:storage.diskCleanup.checkNow"
                            },
                        ),
                        is_off_limits: !settings.enabled || is_checking() || is_changed,
                        onclick: check,
                    }
                }
                if had_room() {
                    div { class: "text-xs text-txt-tertiary",
                        {texts.get("admin:storage.diskCleanup.checkedNothing")}
                    }
                }
                div { class: "text-xs text-txt-tertiary",
                    {last_run(texts, status().and_then(|status| status.last_run))}
                }
            }
        }
    }
}

fn last_run(texts: Texts, run: Option<DiskRun>) -> String {
    let Some(run) = run else {
        return texts.get("admin:storage.diskCleanup.neverRan");
    };
    let stage = match run.stage {
        DiskStage::Safe => "admin:storage.diskCleanup.stage.safe",
        DiskStage::Media => "admin:storage.diskCleanup.stage.media",
    };
    texts.count_with(
        "admin:storage.diskCleanup.lastRun",
        run.deleted_files,
        &[
            ("when", &texts.date(run.at, DateStyle::DateTime)),
            ("before", &texts.tenths(run.used_percent_before)),
            ("after", &texts.tenths(run.used_percent_after)),
            ("size", &texts.bytes(run.freed_bytes)),
            ("stage", &texts.get(stage)),
        ],
    )
}

/// How full the disk is, with a mark where the cleaning begins.
#[component]
fn Usage(#[props(!optional)] status: Option<DiskStatus>) -> Element {
    let texts = use_texts();
    let known = status.and_then(|status| Some((status.used_percent?, status)));
    let Some((used, status)) = known else {
        return rsx! {
            div { class: "text-xs text-txt-tertiary", {texts.get("admin:storage.diskCleanup.usageUnknown")} }
        };
    };
    let threshold = match status.settings.threshold_percent {
        0 => USUAL_THRESHOLD,
        threshold => threshold,
    };
    let color = if used >= f64::from(threshold) {
        "bg-accent-rose"
    } else {
        "bg-accent-primary"
    };
    rsx! {
        div {
            div { class: "text-xs text-txt-secondary mb-1",
                {
                    texts.fill(
                        "admin:storage.diskCleanup.usage",
                        &[
                            ("percent", &texts.tenths(used)),
                            ("used", &texts.bytes(status.used_bytes.unwrap_or_default())),
                            ("total", &texts.bytes(status.total_bytes.unwrap_or_default())),
                        ],
                    )
                }
            }
            div {
                role: "progressbar",
                "aria-valuemin": "0",
                "aria-valuemax": "100",
                "aria-valuenow": "{used:.0}",
                "aria-label": texts.get("admin:storage.diskCleanup.usageLabel"),
                class: "relative h-2 rounded-full bg-surface-input overflow-hidden",
                div {
                    class: "h-full rounded-full {color}",
                    style: "width:{used.clamp(0.0, 100.0)}%",
                }
                div {
                    class: "absolute top-0 bottom-0 w-px bg-txt-primary/60",
                    style: "left:{threshold}%",
                }
            }
        }
    }
}

/// A number with what it counts.
#[component]
fn Number(
    name: String,
    value: String,
    unit: String,
    is_wrong: bool,
    onchange: Callback<String>,
) -> Element {
    rsx! {
        div { class: "block text-xs text-txt-secondary",
            {name.clone()}
            div { class: "mt-1 flex items-center gap-1.5",
                Line {
                    value,
                    name,
                    is_wrong,
                    class: "input-standard w-20 px-2 py-1 text-sm text-center",
                    onchange,
                }
                span { class: "text-txt-tertiary", {unit} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn draft(threshold: &str, target: &str, age: &str) -> Draft {
        Draft {
            threshold: threshold.to_owned(),
            target: target.to_owned(),
            age: age.to_owned(),
        }
    }

    #[rstest]
    #[case::too_low("49", "10", "30", Refused::Threshold)]
    #[case::too_high("100", "80", "30", Refused::Threshold)]
    #[case::no_number("", "80", "30", Refused::Threshold)]
    #[case::not_whole("90.5", "80", "30", Refused::Threshold)]
    #[case::too_close("90", "86", "30", Refused::Target(85))]
    #[case::too_empty("90", "9", "30", Refused::Target(85))]
    #[case::today("90", "80", "0", Refused::Age)]
    #[case::too_old("90", "80", "3651", Refused::Age)]
    fn numbers_the_server_would_refuse_are_named(
        #[case] threshold: &str,
        #[case] target: &str,
        #[case] age: &str,
        #[case] expected: Refused,
    ) {
        assert_eq!(draft(threshold, target, age).checked(), Err(expected));
    }

    #[rstest]
    #[case("50", "45", "1")]
    #[case("99", "10", "3650")]
    fn the_limits_themselves_are_fine(
        #[case] threshold: &str,
        #[case] target: &str,
        #[case] age: &str,
    ) {
        assert!(draft(threshold, target, age).checked().is_ok());
    }
}
