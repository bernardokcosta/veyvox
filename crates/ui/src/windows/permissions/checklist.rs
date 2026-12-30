use dioxus::prelude::*;
use veyvox_domain::permissions::{Permissions, check_role_change};

use super::groups::{ROLE_GROUPS, name};
use crate::{parts::Check, texts::use_texts, windows::space_parts::SmallTitle};

/// Those of `asked` that somebody who holds `held` cannot give.
pub(crate) fn unheld_of(held: Permissions, asked: Permissions) -> Permissions {
    let bits = asked.iter();
    bits.filter(|bit| check_role_change(held, Permissions::empty(), *bit).is_err())
        .collect()
}

/// Permissions to tick, where there is no role yet that has them.
#[component]
pub(crate) fn Checklist(
    /// All that can be ticked.
    offered: Permissions,
    ticked: Permissions,
    /// Shown, but not to be changed.
    #[props(default)]
    locked: Permissions,
    #[props(default)] is_off: bool,
    onchange: Callback<Permissions>,
) -> Element {
    let texts = use_texts();
    let groups = ROLE_GROUPS.map(|(title, bits)| {
        let bits = bits.iter().copied().filter(|bit| offered.contains(*bit));
        (title, bits.collect::<Vec<_>>())
    });
    rsx! {
        div { class: "space-y-3",
            for (title , bits) in groups.into_iter().filter(|(_, bits)| !bits.is_empty()) {
                div { key: "{title}", class: "min-w-0",
                    SmallTitle { text: texts.get(title) }
                    div { class: "space-y-1",
                        for bit in bits {
                            {
                                let is_locked = is_off || locked.contains(bit);
                                let switch = move || {
                                    if !is_locked {
                                        onchange.call(ticked.symmetric_difference(bit));
                                    }
                                };
                                rsx! {
                                    div {
                                        key: "{bit}",
                                        class: "flex items-center gap-2 text-sm",
                                        class: if is_locked { "opacity-50 cursor-default" } else { "cursor-pointer" },
                                        onclick: move |_| switch(),
                                        Check {
                                            is_on: ticked.contains(bit),
                                            is_off_limits: is_locked,
                                            name: texts.get(name(bit)),
                                            size: 14,
                                            onchange: move |_| switch(),
                                        }
                                        span { class: "text-txt-primary", {texts.get(name(bit))} }
                                    }
                                }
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
    fn only_what_is_asked_for_and_not_held_is_locked() {
        let held = Permissions::VIEW_CHANNEL | Permissions::SPEAK;
        let asked = Permissions::VIEW_CHANNEL | Permissions::BAN_MEMBERS;
        assert_eq!(unheld_of(held, asked), Permissions::BAN_MEMBERS);
        assert_eq!(unheld_of(Permissions::all(), asked), Permissions::empty());
    }
}
