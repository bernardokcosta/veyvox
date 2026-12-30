//! Files for a message: those next to the field, those of a message on its way, and those
//! somebody holds over the conversation.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::{files::Outbound, world::outbox::UploadId};
use veyvox_domain::ids::ConversationId;

use super::{drafts::Drafts, use_talk};
use crate::{
    host::Host,
    parts::{Drawn, Icon},
    texts::use_texts,
    transfers::{Progress, State, Transfer, Transfers, Way, use_transfers},
};

const PICTURE: &str = "M4 16l4.586-4.586a2 2 0 012.828 0L16 16m-2-2l1.586-1.586a2 2 0 012.828 0L20 14m-6-6h.01M6 20h12a2 2 0 002-2V6a2 2 0 00-2-2H6a2 2 0 00-2 2v12a2 2 0 002 2z";
const PAPER: &str = "M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z";
/// In a box of 16.
const BIN: &str = "M5 2a1 1 0 011-1h4a1 1 0 011 1v1h3a1 1 0 110 2h-.08L13 14a2 2 0 01-2 2H5a2 2 0 01-2-2L2.08 5H2a1 1 0 110-2h3V2zm2 0v1h2V2H7z";
const UP: &str = "M12 16V4M7 9l5-5 5 5M5 16v2a2 2 0 002 2h10a2 2 0 002-2v-2";

/// Sends files on their way, for the message that is being written here.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Attach {
    pub(super) place: ConversationId,
    pub(super) drafts: Drafts,
    pub(super) transfers: Transfers,
}

impl Attach {
    pub(super) fn add(self, files: Vec<Outbound>) {
        for file in files {
            if let Some(id) = self.transfers.send(file) {
                self.drafts.attach(self.place, id);
            }
        }
    }

    /// Lets somebody choose files.
    pub(super) fn choose(self, host: &Rc<dyn Host>) {
        let files = host.choose_files();
        self.transfers.spawn(async move { self.add(files.await) });
    }

    /// Takes files and pictures that were copied.
    pub(super) fn paste(self, host: &Rc<dyn Host>) {
        let files = host.copied_files();
        self.transfers.spawn(async move { self.add(files.await) });
    }

    fn remove(self, id: UploadId) {
        self.drafts.detach(self.place, id);
        self.transfers.remove(id);
    }

    /// What is next to the field.
    pub(super) fn staged(self) -> Vec<Transfer> {
        let files = self.drafts.read(self.place).files;
        files
            .into_iter()
            .filter_map(|id| self.transfers.read(id))
            .collect()
    }
}

pub(super) fn use_attach() -> Attach {
    let talk = use_talk();
    let (drafts, transfers) = (use_context(), use_transfers());
    use_hook(|| Attach {
        place: talk.place,
        drafts,
        transfers,
    })
}

/// The files that go with what is being written.
#[component]
pub(super) fn Staged() -> Element {
    let attach = use_attach();
    let staged = attach.staged();
    if staged.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "p-4 flex flex-wrap gap-4 bg-surface-channel/30",
            for transfer in staged {
                if let State::Preparing(percent) = transfer.state {
                    Preparing { key: "{transfer.id:?}", transfer, percent, attach }
                } else {
                    Tile { key: "{transfer.id:?}", transfer, attach }
                }
            }
        }
    }
}

/// A photo or a film that gets lighter.
#[component]
fn Preparing(transfer: Transfer, percent: Option<u8>, attach: Attach) -> Element {
    let texts = use_texts();
    let doing = match percent {
        Some(percent) => texts.fill("chat:composer.preparing.video", &[("percent", &percent)]),
        None => texts.get("chat:composer.preparing.image"),
    };
    let id = transfer.id;
    rsx! {
        div {
            class: "relative bg-surface-channel rounded-lg p-3 w-[220px] shadow-elevation-low border border-border-hard",
            role: "status",
            "aria-live": "polite",
            div {
                class: "text-sm text-txt-primary font-medium truncate",
                title: "{transfer.name}",
                "{transfer.name}"
            }
            div { class: "text-xs text-txt-tertiary mt-0.5",
                {doing}
            }
            div { class: "mt-2 h-1.5 rounded-full bg-surface-input overflow-hidden",
                if let Some(percent) = percent {
                    div {
                        class: "h-full rounded-full bg-accent-primary transition-[width] duration-200",
                        style: "width:{percent}%",
                    }
                } else {
                    div { class: "h-full w-1/3 rounded-full bg-accent-primary animate-pulse" }
                }
            }
            div { class: "mt-2 flex items-center justify-between gap-2",
                button {
                    r#type: "button",
                    class: "text-xs text-txt-secondary hover:text-txt-primary transition-colors underline-offset-2 hover:underline",
                    onclick: move |_| attach.transfers.send_original(id),
                    {texts.get("chat:composer.preparing.sendOriginal")}
                }
                button {
                    r#type: "button",
                    class: "text-xs text-accent-rose hover:text-accent-rose/80 transition-colors",
                    onclick: move |_| attach.remove(id),
                    {texts.get("chat:composer.preparing.cancel")}
                }
            }
        }
    }
}

#[component]
fn Tile(transfer: Transfer, attach: Attach) -> Element {
    let texts = use_texts();
    let id = transfer.id;
    let is_there = transfer.state == State::Done;
    rsx! {
        div { class: "relative group bg-surface-channel rounded-lg p-2 max-w-[200px] shadow-elevation-low border border-border-hard",
            if let Some(preview) = &transfer.preview {
                div { class: "w-[150px] h-[150px] bg-surface-input/40 rounded flex items-center justify-center text-txt-tertiary overflow-hidden",
                    img {
                        src: "{preview}",
                        alt: "{transfer.name}",
                        class: "w-full h-full object-cover",
                    }
                }
            } else if is_picture(&transfer.name) {
                div { class: "w-[150px] h-[150px] bg-surface-input/40 rounded flex items-center justify-center text-txt-tertiary overflow-hidden",
                    Drawn { shape: PICTURE, size: 40, class: "opacity-60" }
                }
            } else {
                div { class: "flex items-center gap-2 text-sm text-txt-secondary py-4 px-2 min-h-[96px] min-w-[150px]",
                    Drawn { shape: PAPER, size: 32, class: "opacity-60 flex-shrink-0" }
                    span { class: "truncate max-w-[120px] font-medium", "{transfer.name}" }
                }
            }
            if is_there {
                button {
                    r#type: "button",
                    class: "absolute -top-2 -right-2 w-7 h-7 bg-accent-rose hover:bg-accent-rose/80 shadow-elevation-high rounded-lg flex items-center justify-center text-white transition-colors z-10 touch-hit",
                    "aria-label": texts.get("chat:composer.removeAttachment"),
                    title: texts.get("chat:composer.removeAttachment"),
                    onclick: move |_| attach.remove(id),
                    Icon { shape: BIN, size: 14, of: 16 }
                }
            } else {
                // What is over the tile is clipped, but not the button beyond its edge.
                div { class: "absolute inset-0 rounded-lg overflow-hidden",
                    Progress { transfer, onabort: move |id| attach.remove(id) }
                }
            }
        }
    }
}

/// By its name, for a picture that cannot be shown.
fn is_picture(name: &str) -> bool {
    let extension = name.rsplit('.').next().unwrap_or_default();
    ["avif", "bmp", "heic", "ico", "jxl", "svg", "tif", "tiff"]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
}

/// A file of a message that is on its way.
#[component]
pub(super) fn Underway(id: UploadId) -> Element {
    let transfers = use_transfers();
    let transfer = use_memo(move || transfers.read(id));
    rsx! {
        div { class: "relative w-[140px] h-[96px] rounded-lg overflow-hidden bg-surface-channel",
            if let Some(transfer) = transfer() {
                if let Some(preview) = &transfer.preview {
                    img { src: "{preview}", alt: "", class: "w-full h-full object-cover" }
                }
                if transfer.way == Way::ToServer && transfer.state != State::Aborted {
                    Progress { transfer, onabort: move |id| transfers.abort(id) }
                }
            }
        }
    }
}

/// Says that files can be dropped here. It is in nobody's way.
#[component]
pub(super) fn DropHint() -> Element {
    let texts = use_texts();
    rsx! {
        div {
            "aria-hidden": "true",
            class: "drop-scrim absolute inset-0 z-[140] flex items-center justify-center p-3 pointer-events-none animate-fade-in",
            div { class: "w-full h-full rounded-[14px] border-2 border-dashed border-accent-primary/50 flex items-center justify-center",
                div { class: "glass-bubble rounded-[14px] px-6 py-4 flex flex-col items-center gap-2 text-center",
                    Drawn { shape: UP, size: 32, line: 1.75, class: "text-accent-primary" }
                    span { class: "text-[16px] font-semibold text-txt-primary",
                        {texts.get("chat:composer.dropTitle")}
                    }
                    span { class: "text-[13px] text-txt-tertiary",
                        {texts.get("chat:composer.dropHint")}
                    }
                }
            }
        }
    }
}
