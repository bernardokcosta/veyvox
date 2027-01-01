use dioxus::prelude::*;

use super::{create_space::Create, join_space::Join};
use crate::{
    frame::use_can_create,
    layers::Dialog,
    parts::Drawn,
    pocket::shapes::{JOIN, PLUS},
    texts::use_texts,
    windows::use_windows,
};

/// The two ways to one more space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Create,
    Join,
}

impl Way {
    const ALL: [Self; 2] = [Self::Create, Self::Join];

    const fn label(self) -> &'static str {
        match self {
            Self::Create => "spaces:create.submit",
            Self::Join => "spaces:join.way",
        }
    }

    const fn shape(self) -> &'static str {
        match self {
            Self::Create => PLUS,
            Self::Join => JOIN,
        }
    }
}

/// Makes a space, or enters one with an invite. What was written in one stays while somebody
/// looks at the other.
#[component]
pub(in super::super) fn AddSpace() -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let can_create = use_can_create();
    let mut chosen = use_signal(|| Way::Create);
    let way = if can_create { chosen() } else { Way::Join };
    rsx! {
        Dialog {
            title: texts.get(if can_create { "spaces:sidebar.addSpace" } else { "spaces:join.title" }),
            is_bare: true,
            onclose: move |()| windows.close(),
            if can_create {
                div { class: "px-4 pt-3 flex-shrink-0",
                    div { class: "panel p-1 grid grid-cols-2 gap-1",
                        for own in Way::ALL {
                            button {
                                key: "{own.label()}",
                                r#type: "button",
                                class: "page-tab min-w-0",
                                class: if way == own { "page-tab-on" } else { "page-tab-off" },
                                "aria-pressed": "{way == own}",
                                onclick: move |_| chosen.set(own),
                                Drawn { shape: own.shape(), size: 16 }
                                span { class: "truncate", {texts.get(own.label())} }
                            }
                        }
                    }
                }
                Create { is_shown: way == Way::Create }
            }
            Join { is_shown: way == Way::Join }
        }
    }
}
