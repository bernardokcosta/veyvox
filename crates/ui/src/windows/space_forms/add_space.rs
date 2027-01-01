use dioxus::prelude::*;

use super::{create_space::Create, join_space::Join};
use crate::{
    frame::use_can_create,
    layers::Dialog,
    pocket::shapes::{JOIN, PLUS},
    texts::use_texts,
    windows::{space_parts::Ways, use_windows},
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
                Ways {
                    ways: Way::ALL.map(|way| (way, texts.get(way.label()), way.shape())).to_vec(),
                    chosen: way,
                    onchoose: move |way| chosen.set(way),
                }
                Create { is_shown: way == Way::Create }
            }
            Join { is_shown: way == Way::Join }
        }
    }
}
