//! What the files take up, how large one may be, and getting rid of those nobody needs.

mod cleaning;
mod disk;
mod limit;

use dioxus::prelude::*;
use veyvox_client::api::Failure;
use veyvox_protocol::admin::{FileKind, StorageStats};

use self::{
    cleaning::{Cleaning, What},
    disk::Disk,
    limit::{Limit, SizeLimit},
};
use super::{
    decided::Decided,
    parts::{BOX, Heading, Label, NotYet, Wrong},
};
use crate::{account::use_api, texts::use_texts};

/// What stands for the kind in the list. The server's own words, as nothing translates them.
const fn kind_name(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Audio => "audio",
        FileKind::Document => "document",
        FileKind::Image => "image",
        FileKind::Other => "other",
        FileKind::Video => "video",
    }
}

#[component]
pub(super) fn Storage(decided: Decided) -> Element {
    let texts = use_texts();
    let account = use_api();
    let mut stats = use_signal(|| None::<StorageStats>);
    let mut failure = use_signal(|| None::<Failure>);
    // Counts how often somebody wanted everything anew.
    let mut turn = use_signal(|| 0_u32);
    let load = move || async move {
        let Some(api) = account.peek().clone() else {
            return;
        };
        failure.set(None);
        match api.storage_stats().await {
            Ok(answer) => stats.set(Some(answer)),
            Err(why) => failure.set(Some(why)),
        }
    };
    use_future(load);
    let reload = use_callback(move |()| {
        spawn(load());
    });
    let Some(shown) = stats() else {
        return rsx! {
            NotYet {
                waiting: texts.get("admin:storage.loading"),
                failure: failure(),
                onretry: reload,
            }
        };
    };
    let has_unseen = shown.orphaned_files > 0 || shown.unlinked_attachments > 0;
    rsx! {
        div { class: "space-y-5",
            Heading {
                title: texts.get("admin:storage.title"),
                hint: texts.get("admin:storage.description"),
            }
            Overview { stats: shown.clone() }
            if !shown.breakdown.is_empty() {
                div {
                    Label { text: texts.get("admin:storage.breakdown.label") }
                    div { class: "{BOX} space-y-1.5",
                        for kind in shown.breakdown {
                            div {
                                key: "{kind.kind:?}",
                                class: "flex items-center justify-between text-sm",
                                span { class: "text-txt-secondary capitalize", {kind_name(kind.kind)} }
                                span { class: "text-txt-tertiary",
                                    {
                                        texts.count_with(
                                            "admin:storage.breakdown.entry",
                                            kind.count,
                                            &[("size", &texts.bytes(kind.size))],
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(settings) = decided.get() {
                Disk { decided, settings: settings.disk_cleanup }
                div {
                    Label { text: texts.get("admin:storage.uploadLimit.label") }
                    div { class: "{BOX} space-y-3",
                        SizeLimit { decided, limit: Limit::File, saved_mb: settings.max_upload_size_mb }
                        div { class: "pt-3 border-t border-tint/[0.04]",
                            SizeLimit {
                                decided,
                                limit: Limit::Sticker,
                                saved_mb: settings.max_sticker_size_mb,
                            }
                        }
                    }
                }
            }
            for turn in [turn()] {
                Cleaning {
                    key: "{turn}",
                    what: What::Unseen,
                    has_any: has_unseen,
                    ondone: reload,
                }
            }
            Cleaning { what: What::Unfinished, has_any: true, ondone: reload }
            Cleaning { what: What::OldMedia, has_any: true, ondone: reload }
            if let Some(failure) = failure() {
                Wrong { text: texts.failure(&failure) }
            }
            button {
                r#type: "button",
                class: "text-sm text-accent-primary hover:underline",
                onclick: move |_| {
                    turn += 1;
                    reload.call(());
                },
                {texts.get("admin:storage.refresh")}
            }
        }
    }
}

#[component]
fn Overview(stats: StorageStats) -> Element {
    let texts = use_texts();
    let tiles = [
        ("totalFiles", stats.total_files, stats.total_size, false),
        (
            "referenced",
            stats.referenced_files,
            stats.referenced_size,
            false,
        ),
        (
            "orphanedFiles",
            stats.orphaned_files,
            stats.orphaned_size,
            true,
        ),
        (
            "unlinkedUploads",
            stats.unlinked_attachments,
            stats.unlinked_size,
            true,
        ),
        (
            "staleUploads",
            stats.stale_tus_sessions,
            stats.stale_tus_size,
            true,
        ),
    ];
    rsx! {
        div {
            Label { text: texts.get("admin:storage.overview.label") }
            div { class: "grid grid-cols-2 gap-2",
                for (name , count , size , is_waste) in tiles {
                    div { key: "{name}", class: BOX,
                        div { class: "text-xs text-txt-tertiary mb-0.5",
                            {texts.get(&format!("admin:storage.overview.{name}"))}
                        }
                        div {
                            class: "text-lg font-semibold",
                            class: if is_waste && count > 0 { "text-accent-amber" } else { "text-txt-primary" },
                            {texts.number(count)}
                        }
                        div { class: "text-xs text-txt-tertiary", {texts.bytes(size)} }
                    }
                }
            }
        }
    }
}
