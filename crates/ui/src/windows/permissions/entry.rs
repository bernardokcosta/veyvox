//! What an override says for one role or person.

use dioxus::prelude::*;
use veyvox_domain::permissions::{OverrideRule, Permissions};

use super::{groups::Bits, groups::name, lock_note::UnheldLock};
use crate::{
    parts::{Icon, Say, ThreeWay, shapes::LOCK},
    texts::use_texts,
    windows::space_parts::{NO_COLOR, REMOVE},
};

const UNFOLD: &str = "M7.41 8.59L12 13.17l4.59-4.58L18 10l-6 6-6-6z";

/// What somebody may do with it.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Limits {
    /// Why nothing of it can be changed.
    pub(super) read_only: Option<String>,
    /// What they do not hold, so that it stays as it is.
    pub(super) unheld: Permissions,
    /// What the channel denies everybody, whatever is written here.
    pub(super) forced: Permissions,
    /// It sets something they do not hold, so it has to stay.
    pub(super) must_stay: bool,
}

fn say(rule: OverrideRule, forced: Permissions, bit: Permissions) -> Say {
    if forced.contains(bit) {
        Say::Deny
    } else if rule.allow.contains(bit) {
        Say::Allow
    } else if rule.deny.contains(bit) {
        Say::Deny
    } else {
        Say::Nothing
    }
}

fn with(rule: OverrideRule, bit: Permissions, say: Say) -> OverrideRule {
    let mut rule = OverrideRule {
        allow: rule.allow.difference(bit),
        deny: rule.deny.difference(bit),
    };
    match say {
        Say::Allow => rule.allow |= bit,
        Say::Deny => rule.deny |= bit,
        Say::Nothing => {}
    }
    rule
}

/// A line that opens to all its permissions.
#[component]
pub(super) fn Entry(
    label: String,
    #[props(!optional)] color: Option<String>,
    bits: Bits,
    rule: OverrideRule,
    limits: Limits,
    onchange: Callback<OverrideRule>,
    onremove: Callback<()>,
) -> Element {
    let texts = use_texts();
    let mut is_open = use_signal(|| false);
    let said = bits
        .iter()
        .filter(|bit| say(rule, limits.forced, **bit) != Say::Nothing)
        .count();
    let is_read_only = limits.read_only.is_some();
    let must_stay = is_read_only || limits.must_stay;
    let note = limits.read_only.clone().or_else(|| {
        let has_locked = bits.iter().any(|bit| limits.unheld.contains(*bit));
        has_locked.then(|| texts.get("spaces:permissions.unheldLocked"))
    });
    let removing = texts.get(if is_read_only {
        "spaces:permissions.aboveYouShort"
    } else if limits.must_stay {
        "spaces:permissions.removeUnheldShort"
    } else {
        "spaces:permissions.removeOverride"
    });
    let color = color.unwrap_or_else(|| NO_COLOR.to_owned());
    rsx! {
        div { class: "rounded-lg bg-tint/[0.02] overflow-hidden",
            div { class: "flex items-center hover:bg-interactive-hover transition-colors",
                button {
                    r#type: "button",
                    "aria-expanded": "{is_open}",
                    class: "flex-1 min-w-0 flex items-center gap-2 pl-3 pr-1.5 py-2 text-left touch:min-h-10",
                    onclick: move |_| is_open.toggle(),
                    span {
                        class: "w-3 h-3 rounded-full flex-shrink-0",
                        style: "background-color:{color}",
                    }
                    span { class: "text-sm font-medium text-txt-primary flex-1 truncate", {label.clone()} }
                    if !is_open() && said > 0 {
                        span { class: "text-[11px] text-txt-tertiary flex-shrink-0",
                            {texts.count("spaces:permissions.overrideCount", said as u64)}
                        }
                    }
                    Icon {
                        shape: UNFOLD,
                        size: 16,
                        class: if is_open() { "text-txt-tertiary transition-transform flex-shrink-0 rotate-180" } else { "text-txt-tertiary transition-transform flex-shrink-0" },
                    }
                }
                button {
                    r#type: "button",
                    class: "w-7 h-7 mr-1.5 flex items-center justify-center rounded text-txt-tertiary transition-colors touch-hit",
                    class: if must_stay { "opacity-40 cursor-not-allowed" } else { "hover:text-accent-rose hover:bg-accent-rose/10" },
                    disabled: must_stay,
                    title: removing,
                    "aria-label": texts.fill("spaces:permissions.removeOverrideFor", &[("name", &label)]),
                    onclick: move |_| onremove.call(()),
                    Icon { shape: REMOVE, size: 14 }
                }
            }
            if is_open() {
                div { class: "px-3 pb-3 space-y-1.5 border-t border-tint/[0.04] pt-2",
                    if let Some(note) = note {
                        div { class: "flex items-start gap-2 pb-1 text-[12px] leading-snug text-txt-tertiary",
                            Icon {
                                shape: LOCK,
                                size: 12,
                                class: "flex-shrink-0 mt-[2px]",
                            }
                            span { {note} }
                        }
                    }
                    for &bit in bits {
                        {
                            let is_unheld = !is_read_only && limits.unheld.contains(bit);
                            let is_locked = is_read_only || is_unheld || limits.forced.contains(bit);
                            let name = texts.get(name(bit));
                            rsx! {
                                div {
                                    key: "{bit}",
                                    class: "flex items-center justify-between gap-3",
                                    span {
                                        class: "text-[13px] text-txt-secondary",
                                        class: if is_locked { "opacity-60" },
                                        {name.clone()}
                                    }
                                    span { class: "flex items-center gap-2 flex-shrink-0",
                                        if is_unheld {
                                            UnheldLock { title: texts.get("spaces:permissions.unheldPermission") }
                                        }
                                        ThreeWay {
                                            value: say(rule, limits.forced, bit),
                                            is_locked,
                                            name,
                                            onchange: move |say| onchange.call(with(rule, bit, say)),
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if !is_read_only {
                        div { class: "flex items-center justify-between gap-3 pt-2.5 !mt-2.5 border-t border-tint/[0.04]",
                            span { class: "text-[12px] leading-snug text-txt-tertiary",
                                if limits.must_stay {
                                    {texts.get("spaces:permissions.removeUnheld")}
                                } else {
                                    {texts.get("spaces:permissions.removeOverrideHint")}
                                }
                            }
                            button {
                                r#type: "button",
                                class: "flex-shrink-0 px-2.5 py-1 rounded text-[12.5px] font-medium text-accent-rose transition-colors touch:min-h-10",
                                class: if limits.must_stay { "opacity-40 cursor-not-allowed" } else { "hover:bg-accent-rose/10" },
                                disabled: limits.must_stay,
                                onclick: move |_| onremove.call(()),
                                {texts.get("spaces:permissions.removeOverride")}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saying_something_about_one_permission_leaves_the_others() {
        let rule = OverrideRule {
            allow: Permissions::SPEAK,
            deny: Permissions::STREAM,
        };
        let denied = with(rule, Permissions::SPEAK, Say::Deny);
        assert_eq!(denied.allow, Permissions::empty());
        assert_eq!(denied.deny, Permissions::STREAM | Permissions::SPEAK);
        let nothing = with(denied, Permissions::STREAM, Say::Nothing);
        assert_eq!(nothing.deny, Permissions::SPEAK);
    }

    #[test]
    fn what_the_channel_forces_is_denied_whatever_the_rule_says() {
        let rule = OverrideRule {
            allow: Permissions::SPEAK,
            ..OverrideRule::default()
        };
        assert_eq!(say(rule, Permissions::SPEAK, Permissions::SPEAK), Say::Deny);
        assert_eq!(
            say(rule, Permissions::empty(), Permissions::SPEAK),
            Say::Allow
        );
    }
}
