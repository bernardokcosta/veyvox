use dioxus::prelude::*;
use veyvox_domain::stickers::PackStatus;
use veyvox_protocol::stickers::StorePack;

use super::{
    card::{Cover, Expected, Nothing, Stage},
    desk::{Edited, StoreDesk, objection, stage},
};
use crate::{parts::Drawn, texts::use_texts};

const BIN: &str =
    "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2";

/// The packs one made for the store.
#[component]
pub(super) fn Created(desk: StoreDesk) -> Element {
    let texts = use_texts();
    let mut edited = desk.edited;
    rsx! {
        div { class: "flex items-center justify-between mb-5",
            p { class: "text-xs text-txt-tertiary", {texts.get("chat:stickers.collectionHint")} }
            button {
                r#type: "button",
                class: "sticker-primary-button text-xs",
                onclick: move |_| edited.set(Some(Edited::New)),
                "+ "
                {texts.get("chat:stickers.createPack")}
            }
        }
        match &*desk.created.read() {
            None => rsx! {
                Expected { height: "h-20" }
            },
            Some(packs) if packs.is_empty() => rsx! {
                Nothing { text: texts.get("chat:stickers.noPacks"),
                    button {
                        r#type: "button",
                        class: "sticker-secondary-button mt-3 text-xs",
                        onclick: move |_| edited.set(Some(Edited::New)),
                        {texts.get("chat:stickers.createPack")}
                    }
                }
            },
            Some(packs) => rsx! {
                div { class: "space-y-3",
                    for pack in packs.iter().cloned() {
                        Row { key: "{pack.id}", desk, pack }
                    }
                }
            },
        }
    }
}

/// What can be done with the stickers of a pack now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    /// It is out there. They are changed in another version.
    StartVersion,
    Edit,
    /// Admins look at them.
    Wait,
}

impl Work {
    fn on(pack: &StorePack) -> Self {
        if pack.status == PackStatus::Approved && pack.editing.is_none() {
            Self::StartVersion
        } else if stage(pack) == PackStatus::PendingReview {
            Self::Wait
        } else {
            Self::Edit
        }
    }
}

#[component]
fn Row(desk: StoreDesk, pack: ReadSignal<StorePack>) -> Element {
    let texts = use_texts();
    let shown = pack.read();
    let version = shown
        .editing
        .as_ref()
        .map_or(shown.current_version, |editing| editing.editing_version);
    let count = u64::try_from(shown.item_count).unwrap_or_default();
    let count = texts.count("chat:stickers.stickersCount", count);
    let (mut edited, mut deleting) = (desk.edited, desk.deleting);
    rsx! {
        div { class: "p-4 rounded-xl border border-border-soft bg-surface-base/60 flex flex-col gap-3",
            div { class: "flex items-center justify-between gap-4",
                div { class: "flex items-center gap-3 min-w-0",
                    Cover { address: shown.cover_url.clone(), name: shown.name.clone() }
                    div { class: "min-w-0",
                        div { class: "flex items-center gap-2",
                            h4 { class: "text-sm font-semibold text-txt-primary truncate", {shown.name.clone()} }
                            Stage { pack }
                        }
                        p { class: "text-xs text-txt-tertiary truncate", "v{version} · {count}" }
                    }
                }
                div { class: "flex items-center gap-2 shrink-0",
                    button {
                        r#type: "button",
                        class: "sticker-secondary-button text-xs",
                        onclick: move |_| desk.preview_draft(pack.peek().id.clone()),
                        {texts.get("chat:stickers.viewStickers")}
                    }
                    match Work::on(&shown) {
                        Work::StartVersion => rsx! {
                            button {
                                r#type: "button",
                                class: "sticker-secondary-button text-xs",
                                onclick: move |_| desk.start_version(pack.peek().id.clone()),
                                {texts.get("chat:stickers.newVersion")}
                            }
                        },
                        Work::Edit => rsx! {
                            button {
                                r#type: "button",
                                class: "sticker-secondary-button text-xs",
                                onclick: move |_| edited.set(Some(Edited::Pack(pack.peek().id.clone()))),
                                {texts.get("chat:stickers.editPack")}
                            }
                        },
                        Work::Wait => rsx! {},
                    }
                    button {
                        r#type: "button",
                        "aria-label": texts.get("chat:stickers.deletePack"),
                        title: texts.get("chat:stickers.deletePack"),
                        class: "sticker-icon-button text-txt-danger hover:bg-accent-rose/10",
                        onclick: move |_| deleting.set(Some(pack.peek().clone())),
                        Drawn { shape: BIN, size: 15 }
                    }
                }
            }
            if stage(&shown) == PackStatus::PendingReview {
                div { class: "text-[11px] text-accent-amber/90 flex items-center gap-1.5 pl-1",
                    span { "⏳" }
                    span { {texts.get("chat:stickers.pendingReviewHint")} }
                }
            }
            if let Some(objection) = objection(&shown) {
                div { class: "p-2.5 rounded-lg bg-accent-rose/10 border border-accent-rose/20 text-xs text-txt-danger",
                    span { class: "font-semibold", {texts.get("chat:stickers.reviewNotes")} ": " }
                    span { {objection.to_owned()} }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    fn pack(status: &str, editing: Option<&str>) -> StorePack {
        let mut pack = json!({
            "id": "a", "name": "Cats", "description": null, "creatorId": null, "creatorName": null,
            "coverAssetId": null, "coverUrl": null, "currentVersion": 1, "status": status,
            "itemCount": 3, "createdAt": 1, "updatedAt": 2,
        });
        if let Some(editing) = editing {
            pack["editingVersion"] = 2.into();
            pack["editingStatus"] = editing.into();
        }
        serde_json::from_value(pack).unwrap()
    }

    #[rstest]
    #[case::new("draft", Some("draft"), Work::Edit)]
    #[case::waiting("pending_review", Some("pending_review"), Work::Wait)]
    #[case::sent_back("rejected", Some("rejected"), Work::Edit)]
    #[case::out_there("approved", None, Work::StartVersion)]
    #[case::next_version("approved", Some("draft"), Work::Edit)]
    #[case::next_version_waits("approved", Some("pending_review"), Work::Wait)]
    fn a_pack_is_worked_on_unless_admins_look_at_it(
        #[case] status: &str,
        #[case] editing: Option<&str>,
        #[case] expected: Work,
    ) {
        assert_eq!(Work::on(&pack(status, editing)), expected);
    }
}
