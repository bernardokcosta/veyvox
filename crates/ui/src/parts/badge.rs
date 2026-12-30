use dioxus::prelude::*;

use crate::texts::use_texts;

/// Larger counts are not written out.
const MOST: u32 = 99;

/// How many are waiting, at the corner of an icon. The number is for the eyes; `label`
/// is what is read aloud.
#[component]
pub(crate) fn CountBadge(count: u32, label: String, #[props(default)] muted: bool) -> Element {
    let colors = if muted {
        "bg-interactive-muted text-txt-secondary"
    } else {
        "bg-notification text-surface-base"
    };
    rsx! {
        span { class: "absolute -right-1.5 -top-1.5 z-10 pointer-events-none",
            span {
                "aria-hidden": "true",
                class: "block min-w-[18px] h-[18px] px-1 rounded-full text-[10px] leading-[18px] font-bold text-center ring-2 ring-surface-base {colors}",
                {shortened(count)}
            }
            span { class: "sr-only", {label} }
        }
    }
}

/// `99+` instead of anything larger.
pub(crate) fn shortened(count: u32) -> String {
    if count > MOST {
        format!("{MOST}+")
    } else {
        count.to_string()
    }
}

/// Says that a program writes, not a person.
#[component]
pub(crate) fn BotBadge(#[props(default)] class: &'static str) -> Element {
    let texts = use_texts();
    rsx! {
        span { class: "inline-flex items-center px-1.5 py-0.5 rounded-full text-[10px] font-semibold border-2 border-purple-500 text-purple-500 leading-none {class}",
            {texts.get("common:actions.bot")}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_count_is_not_written_out() {
        assert_eq!(shortened(99), "99");
        assert_eq!(shortened(100), "99+");
    }
}
