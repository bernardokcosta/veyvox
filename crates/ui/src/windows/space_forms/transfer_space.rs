use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;

use crate::{
    account::use_view,
    layers::{Above, Kind},
    texts::use_texts,
    windows::{
        space_parts::{Heir, Heirs, Rich, use_transfer},
        use_windows,
    },
};

/// Makes somebody else the owner of a space.
#[component]
pub(crate) fn TransferSpace(space: SpaceId) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let mut chosen = use_signal(|| None::<Heir>);
    let transfer = use_transfer(space, Callback::new(move |()| windows.close()));
    let name = use_view(move |world| {
        let space = &world.space(space)?.space;
        (space.owner_id == world.me().id).then(|| space.name.clone())
    });
    let name = name.flatten();
    let is_gone = name.is_none();
    use_effect(use_reactive!(|is_gone| {
        if is_gone {
            windows.close();
        }
    }));
    let Some(name) = name else {
        return rsx! {};
    };
    // Escape goes back first.
    let back = move |()| {
        if chosen.peek().is_some() {
            chosen.set(None);
        } else {
            windows.close();
        }
    };
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: back,
            div { class: "fixed inset-0 z-[200] flex items-center justify-center",
                div {
                    class: "absolute inset-0 bg-black/50",
                    onclick: move |_| windows.close(),
                }
                div {
                    role: "dialog",
                    "aria-modal": "true",
                    "aria-label": texts.get("spaces:ownership.title"),
                    class: "relative w-[380px] max-h-[480px] glass-modal rounded-xl flex flex-col animate-slide-up",
                    div { class: "px-4 pt-4 pb-3 border-b border-tint/[0.06]",
                        h3 { class: "text-base font-semibold text-txt-primary", {texts.get("spaces:ownership.title")} }
                        p { class: "text-xs text-txt-tertiary mt-0.5",
                            Rich {
                                pieces: texts.pieces("spaces:ownership.description", &[("name", &name)]),
                                strong: "font-medium text-txt-secondary",
                            }
                        }
                    }
                    if let Some(heir) = chosen() {
                        Sure {
                            space: name,
                            heir: heir.name.clone(),
                            is_busy: transfer.is_busy(),
                            onback: move |()| chosen.set(None),
                            onconfirm: move |()| transfer.to(heir.clone()),
                        }
                    } else {
                        div { class: "flex-1 min-h-0 flex flex-col gap-2 px-3 pt-3 pb-2",
                            Heirs {
                                space,
                                size: 32,
                                class: "flex-1 min-h-0",
                                onchoose: move |heir| chosen.set(Some(heir)),
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Asks once more.
#[component]
fn Sure(
    space: String,
    heir: String,
    is_busy: bool,
    onback: Callback<()>,
    onconfirm: Callback<()>,
) -> Element {
    let texts = use_texts();
    let named = [
        ("space", &space as &dyn std::fmt::Display),
        ("member", &heir),
    ];
    rsx! {
        div { class: "p-4 flex flex-col gap-4",
            div { class: "p-3 rounded-lg bg-accent-amber/10 border border-accent-amber/20",
                p { class: "text-sm text-txt-secondary",
                    Rich {
                        pieces: texts.pieces("spaces:ownership.confirmQuestion", &named),
                        strong: "font-semibold text-txt-primary",
                    }
                }
                p { class: "text-xs text-txt-tertiary mt-1.5", {texts.get("spaces:ownership.regularMember")} }
            }
            div { class: "flex gap-3",
                button {
                    r#type: "button",
                    class: "flex-1 py-2.5 text-sm font-medium text-txt-secondary bg-interactive-hover hover:bg-interactive-selected rounded-lg transition-colors disabled:opacity-50 touch:min-h-10",
                    disabled: is_busy,
                    onclick: move |_| onback.call(()),
                    {texts.get("common:actions.cancel")}
                }
                button {
                    r#type: "button",
                    class: "flex-1 py-2.5 bg-accent-amber hover:bg-accent-amber/80 text-white text-sm font-medium rounded-lg transition-colors disabled:opacity-50 touch:min-h-10",
                    disabled: is_busy,
                    onclick: move |_| onconfirm.call(()),
                    if is_busy {
                        {texts.get("spaces:ownership.transferring")}
                    } else {
                        {texts.get("spaces:ownership.confirm")}
                    }
                }
            }
        }
    }
}
