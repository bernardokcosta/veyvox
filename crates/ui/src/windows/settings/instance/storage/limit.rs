//! How large a file may be, in megabytes or gigabytes.

use dioxus::prelude::*;
use veyvox_protocol::admin::ChangeInstance;

use super::super::{decided::Decided, parts::Line};
use crate::{
    parts::{Tone, use_toasts},
    texts::use_texts,
};

const MEGABYTE: u64 = 1024 * 1024;
const MB_IN_GB: f64 = 1024.0;

/// Which files a limit is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Limit {
    File,
    Sticker,
}

impl Limit {
    const fn name(self) -> &'static str {
        match self {
            Self::File => "admin:storage.uploadLimit.maxFileSize",
            Self::Sticker => "admin:storage.uploadLimit.maxStickerSize",
        }
    }

    const fn saved(self) -> &'static str {
        match self {
            Self::File => "admin:storage.uploadLimit.saved",
            Self::Sticker => "admin:storage.uploadLimit.stickerSaved",
        }
    }

    const fn not_saved(self) -> &'static str {
        match self {
            Self::File => "admin:storage.uploadLimit.saveFailed",
            Self::Sticker => "admin:storage.uploadLimit.stickerSaveFailed",
        }
    }

    fn change(self, megabytes: u32) -> ChangeInstance {
        let size = Some(f64::from(megabytes));
        match self {
            Self::File => ChangeInstance {
                max_upload_size_mb: size,
                ..ChangeInstance::default()
            },
            Self::Sticker => ChangeInstance {
                max_sticker_size_mb: size,
                ..ChangeInstance::default()
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Mb,
    Gb,
}

impl Unit {
    const fn name(self) -> &'static str {
        match self {
            Self::Mb => "MB",
            Self::Gb => "GB",
        }
    }
}

/// A size as somebody types it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Typed {
    text: String,
    unit: Unit,
}

impl Typed {
    fn of(megabytes: i64) -> Self {
        let megabytes = u32::try_from(megabytes).unwrap_or(u32::MAX);
        if f64::from(megabytes) >= MB_IN_GB {
            Self {
                text: short(f64::from(megabytes) / MB_IN_GB),
                unit: Unit::Gb,
            }
        } else {
            Self {
                text: megabytes.to_string(),
                unit: Unit::Mb,
            }
        }
    }

    fn number(&self) -> Option<f64> {
        let number: f64 = self.text.trim().parse().ok()?;
        (number.is_finite() && number > 0.0).then_some(number)
    }

    /// The size in whole megabytes, which is what the server keeps.
    fn megabytes(&self) -> Option<u32> {
        let number = self.number()?;
        let megabytes = match self.unit {
            Unit::Mb => number,
            Unit::Gb => number * MB_IN_GB,
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is above zero, and one that is too large becomes the largest"
        )]
        let whole = megabytes.round() as u32;
        (whole >= 1).then_some(whole)
    }

    /// The same size, or the same text if it is none.
    fn in_unit(&self, unit: Unit) -> Self {
        let text = match self.number() {
            Some(number) if unit != self.unit => match unit {
                Unit::Gb => short(number / MB_IN_GB),
                Unit::Mb => format!("{:.0}", number * MB_IN_GB),
            },
            _ => self.text.clone(),
        };
        Self { text, unit }
    }
}

/// With at most three decimals: "1.5".
fn short(number: f64) -> String {
    let text = format!("{number:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[component]
pub(super) fn SizeLimit(decided: Decided, limit: Limit, saved_mb: i64) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let mut typed = use_signal(|| Typed::of(saved_mb));
    let mut is_busy = use_signal(|| false);
    use_effect(use_reactive!(|saved_mb| typed.set(Typed::of(saved_mb))));
    let megabytes = typed.read().megabytes();
    let is_changed = megabytes.is_some_and(|size| i64::from(size) != saved_mb);
    let save = move |_| {
        let Some(size) = megabytes else {
            return;
        };
        is_busy.set(true);
        spawn(async move {
            match decided.change(limit.change(size)).await {
                Ok(_) => {
                    let size = texts.bytes(u64::from(size) * MEGABYTE);
                    toasts.show(
                        Tone::Success,
                        texts.fill(limit.saved(), &[("limit", &size)]),
                    );
                }
                Err(_) => toasts.warn(texts.get(limit.not_saved())),
            }
            is_busy.set(false);
        });
    };
    let name = texts.get(limit.name());
    rsx! {
        div { class: "flex flex-wrap items-center gap-x-3 gap-y-2",
            span { class: "text-sm text-txt-secondary whitespace-nowrap", {name.clone()} }
            div { class: "flex items-center gap-3",
                Line {
                    value: typed.read().text.clone(),
                    name,
                    is_wrong: megabytes.is_none(),
                    class: "input-standard w-24 px-2 py-1 text-sm text-center",
                    onchange: move |text| typed.write().text = text,
                }
                div { class: "flex items-center gap-0.5 rounded-lg bg-surface-input p-0.5",
                    for unit in [Unit::Mb, Unit::Gb] {
                        button {
                            key: "{unit:?}",
                            r#type: "button",
                            "aria-pressed": "{typed.read().unit == unit}",
                            class: "px-2.5 py-1 rounded text-[12px] font-medium transition-colors touch:min-h-10",
                            class: if typed.read().unit == unit { "bg-accent-primary text-white" } else { "text-txt-tertiary hover:text-txt-primary" },
                            onclick: move |_| {
                                let next = typed.peek().in_unit(unit);
                                typed.set(next);
                            },
                            {unit.name()}
                        }
                    }
                }
            }
            button {
                r#type: "button",
                class: "px-3 py-1 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-lg transition-colors disabled:opacity-50 ml-auto touch:min-h-10",
                disabled: !is_changed || is_busy(),
                onclick: save,
                {texts.get(if is_busy() { "common:states.saving" } else { "common:actions.save" })}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn typed(text: &str, unit: Unit) -> Typed {
        Typed {
            text: text.to_owned(),
            unit,
        }
    }

    #[rstest]
    #[case(100, "100", Unit::Mb)]
    #[case(1024, "1", Unit::Gb)]
    #[case(1536, "1.5", Unit::Gb)]
    #[case(1100, "1.074", Unit::Gb)]
    fn a_size_is_shown_in_the_unit_it_is_short_in(
        #[case] megabytes: i64,
        #[case] text: &str,
        #[case] unit: Unit,
    ) {
        assert_eq!(Typed::of(megabytes), typed(text, unit));
        assert_eq!(
            Typed::of(megabytes).megabytes().map(i64::from),
            Some(megabytes)
        );
    }

    #[rstest]
    #[case::whole("100", Unit::Mb, Some(100))]
    #[case::rounded("1.6", Unit::Mb, Some(2))]
    #[case::gigabytes(" 1.5 ", Unit::Gb, Some(1536))]
    #[case::too_small("0.4", Unit::Mb, None)]
    #[case::small_but_enough("0.001", Unit::Gb, Some(1))]
    #[case::nothing("", Unit::Mb, None)]
    #[case::zero("0", Unit::Gb, None)]
    #[case::less("-5", Unit::Mb, None)]
    #[case::a_word("inf", Unit::Mb, None)]
    fn what_is_typed_becomes_whole_megabytes(
        #[case] text: &str,
        #[case] unit: Unit,
        #[case] expected: Option<u32>,
    ) {
        assert_eq!(typed(text, unit).megabytes(), expected);
    }

    #[rstest]
    #[case("512", Unit::Mb, Unit::Gb, "0.5")]
    #[case("1.5", Unit::Gb, Unit::Mb, "1536")]
    #[case("100", Unit::Mb, Unit::Mb, "100")]
    #[case::not_a_number("x", Unit::Mb, Unit::Gb, "x")]
    fn another_unit_keeps_the_size(
        #[case] text: &str,
        #[case] from: Unit,
        #[case] to: Unit,
        #[case] expected: &str,
    ) {
        assert_eq!(typed(text, from).in_unit(to), typed(expected, to));
    }
}
