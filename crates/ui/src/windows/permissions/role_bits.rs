//! What a role may do, in groups.

use dioxus::prelude::*;
use veyvox_domain::permissions::{Permissions, check_role_change};

use super::{
    groups::{Bits, ROLE_GROUPS, name},
    lock_note::UnheldLock,
};
use crate::{texts::use_texts, windows::space_parts::SmallTitle};

/// Those of `bits` that somebody who holds `held` can neither give nor take.
pub(crate) fn unheld(held: Permissions, bits: Bits) -> Permissions {
    bits.iter()
        .copied()
        .filter(|bit| check_role_change(held, Permissions::empty(), *bit).is_err())
        .collect()
}

/// Whether somebody who holds `held` cannot switch all of them.
pub(crate) fn has_unheld(held: Permissions) -> bool {
    let mut groups = ROLE_GROUPS.iter();
    groups.any(|(_, bits)| !unheld(held, bits).is_empty())
}

/// Every permission a role can have, as switches.
#[component]
pub(crate) fn RoleBits(
    permissions: Permissions,
    /// What somebody has who changes it.
    held: Permissions,
    can_edit: bool,
    onchange: Callback<Permissions>,
) -> Element {
    let texts = use_texts();
    let is_admin = permissions.contains(Permissions::ADMINISTRATOR);
    rsx! {
        for (title , bits) in ROLE_GROUPS {
            div { key: "{title}",
                SmallTitle { text: texts.get(title) }
                div { class: "rounded-lg bg-tint/[0.02] p-3.5",
                    div { class: "space-y-1",
                        for &bit in bits {
                            Bit {
                                key: "{bit}",
                                name: texts.get(name(bit)),
                                // Admins can do everything, whatever else is said.
                                is_on: is_admin || permissions.contains(bit),
                                is_unheld: can_edit && !unheld(held, bits).intersection(bit).is_empty(),
                                is_locked: !can_edit || (is_admin && bit != Permissions::ADMINISTRATOR),
                                is_admin: bit == Permissions::ADMINISTRATOR,
                                onpress: move |()| onchange.call(permissions.symmetric_difference(bit)),
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Bit(
    name: String,
    is_on: bool,
    is_unheld: bool,
    is_locked: bool,
    /// The one that is worth a warning.
    is_admin: bool,
    onpress: Callback<()>,
) -> Element {
    let texts = use_texts();
    let is_locked = is_locked || is_unheld;
    let label = name.clone();
    let color = if is_admin {
        "text-txt-danger font-medium"
    } else {
        "text-txt-primary"
    };
    rsx! {
        button {
            r#type: "button",
            role: "switch",
            "aria-checked": "{is_on}",
            "aria-label": label,
            disabled: is_locked,
            class: "w-full flex items-center justify-between gap-3 py-1.5 px-2 rounded",
            class: if is_locked { "cursor-default" } else { "cursor-pointer hover:bg-interactive-hover" },
            onclick: move |_| onpress.call(()),
            span {
                class: "text-sm text-left {color}",
                class: if is_locked { "opacity-50" },
                {name}
            }
            span { class: "flex items-center gap-2 flex-shrink-0",
                if is_unheld {
                    UnheldLock { title: texts.get("spaces:roles.unheldPermission") }
                }
                span {
                    class: "relative w-9 h-5 rounded-full transition-colors",
                    class: if is_on { "bg-accent-primary" } else { "bg-interactive-muted" },
                    class: if is_locked { "opacity-50" },
                    span {
                        class: "absolute top-0.5 left-0 w-4 h-4 rounded-full bg-white shadow-sm transition-transform",
                        class: if is_on { "translate-x-4" } else { "translate-x-0.5" },
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::groups::TEXT_CHANNEL, *};

    #[test]
    fn nobody_switches_what_they_do_not_have() {
        let held = Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES;
        let locked = unheld(held, TEXT_CHANNEL);
        assert!(!locked.intersects(held));
        assert!(locked.contains(Permissions::MANAGE_MESSAGES));
        assert!(unheld(Permissions::all(), TEXT_CHANNEL).is_empty());
    }
}
