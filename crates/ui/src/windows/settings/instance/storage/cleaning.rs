//! Deleting files that nobody needs: first they are counted, then somebody decides.

use dioxus::prelude::*;
use veyvox_client::api::{Answer, Api, Failure};
use veyvox_protocol::admin::Cleanup;

use super::super::parts::{ActButton, BOX, Label, Line, Look, Words, whole};
use crate::{
    account::use_api,
    parts::{Tone, use_toasts},
    texts::{Texts, use_texts},
};

/// Which files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    /// Those nothing shows.
    Unseen,
    /// Uploads that stopped some hours ago.
    Unfinished,
    /// Files of messages of some days ago.
    OldMedia,
}

impl What {
    const fn title(self) -> &'static str {
        match self {
            Self::Unseen => "admin:storage.cleanup.label",
            Self::Unfinished => "admin:storage.stale.label",
            Self::OldMedia => "admin:storage.media.label",
        }
    }

    /// The age to begin with, for what has one.
    const fn age(self) -> &'static str {
        match self {
            Self::Unseen => "",
            Self::Unfinished => "1",
            Self::OldMedia => "90",
        }
    }

    const fn preview(self) -> &'static str {
        match self {
            Self::Unseen | Self::Unfinished => "admin:storage.cleanup.preview",
            Self::OldMedia => "common:actions.preview",
        }
    }

    const fn run(self) -> &'static str {
        match self {
            Self::Unseen | Self::Unfinished => "admin:storage.cleanup.run",
            Self::OldMedia => "admin:storage.media.run",
        }
    }

    const fn running(self) -> &'static str {
        match self {
            Self::Unseen | Self::Unfinished => "admin:storage.cleanup.running",
            Self::OldMedia => "admin:storage.media.running",
        }
    }

    const fn found(self) -> &'static str {
        match self {
            Self::Unseen => "admin:storage.cleanup.orphanedFiles",
            Self::Unfinished => "admin:storage.stale.sessionFiles",
            Self::OldMedia => "admin:storage.media.files",
        }
    }

    const fn done(self) -> &'static str {
        match self {
            Self::Unseen => "admin:storage.cleanup.cleanedToast",
            Self::Unfinished => "admin:storage.stale.cleanedToast",
            Self::OldMedia => "admin:storage.media.deletedToast",
        }
    }

    /// Whether this can be asked for with that age.
    fn is_sensible(self, age: Option<u32>) -> bool {
        self == Self::Unseen || age.is_some_and(|age| age >= 1)
    }

    async fn ask(self, api: Api, age: u32, dry_run: bool) -> Answer<Cleanup> {
        match self {
            Self::Unseen => api.clean_storage(dry_run).await,
            Self::Unfinished => api.clean_unfinished_uploads(age, dry_run).await,
            Self::OldMedia => api.clean_old_media(age, dry_run).await,
        }
    }
}

/// How many files a cleanup is about, and how large they are.
fn summary(texts: Texts, key: &str, cleanup: &Cleanup) -> String {
    texts.count_with(
        key,
        cleanup.deleted_files,
        &[("size", &texts.bytes(cleanup.freed_bytes))],
    )
}

#[component]
pub(super) fn Cleaning(
    what: What,
    /// Whether there is anything to delete, as far as that is known.
    has_any: bool,
    /// Files were deleted.
    ondone: Callback<()>,
) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let account = use_api();
    let mut age = use_signal(|| what.age().to_owned());
    let mut result = use_signal(|| None::<Cleanup>);
    // Nothing is deleted before somebody saw how much it is.
    let mut is_previewed = use_signal(|| false);
    let mut is_busy = use_signal(|| false);
    let known_age = whole(&age.read());
    let is_sensible = what.is_sensible(known_age);

    let run = use_callback(move |dry_run: bool| {
        let Some(api) = account.peek().clone() else {
            return;
        };
        is_busy.set(true);
        result.set(None);
        spawn(async move {
            let age = whole(&age.peek()).unwrap_or_default();
            let answer: Result<Cleanup, Failure> = what.ask(api, age, dry_run).await;
            is_busy.set(false);
            match answer {
                Ok(cleanup) => {
                    is_previewed.set(dry_run);
                    if !dry_run {
                        toasts.show(Tone::Success, summary(texts, what.done(), &cleanup));
                        ondone.call(());
                    }
                    result.set(Some(cleanup));
                }
                Err(failure) => toasts.warn(texts.failure(&failure)),
            }
        });
    });
    let change_age = move |text: String| {
        age.set(text);
        is_previewed.set(false);
        result.set(None);
    };
    let field = |name: &str, width: &str| {
        rsx! {
            Line {
                value: age(),
                name: texts.get(name),
                is_wrong: !is_sensible,
                is_off_limits: is_busy(),
                class: "input-standard {width} px-2 py-1 text-sm text-center",
                onchange: change_age,
            }
        }
    };
    rsx! {
        div {
            Label { text: texts.get(what.title()) }
            div { class: "{BOX} space-y-3",
                match what {
                    What::Unseen if !has_any => rsx! {
                        div { class: "text-sm text-txt-tertiary", {texts.get("admin:storage.cleanup.nothingFound")} }
                    },
                    What::Unseen => rsx! {},
                    What::Unfinished => rsx! {
                        div { class: "text-xs text-txt-tertiary",
                            Words {
                                pieces: texts.pieces("admin:storage.stale.description", &[]),
                                code: "text-txt-secondary",
                            }
                        }
                        div { class: "flex flex-wrap items-center gap-x-3 gap-y-2",
                            span { class: "text-sm text-txt-secondary whitespace-nowrap",
                                {texts.get("admin:storage.stale.maxAge")}
                            }
                            {field("admin:storage.stale.maxAge", "w-24")}
                        }
                    },
                    What::OldMedia => rsx! {
                        div { class: "flex flex-wrap items-center gap-x-3 gap-y-2",
                            span { class: "text-sm text-txt-secondary whitespace-nowrap",
                                {texts.get("admin:storage.media.olderThan")}
                            }
                            div { class: "flex items-center gap-3",
                                {field("admin:storage.media.olderThan", "w-20")}
                                span { class: "text-sm text-txt-tertiary", {texts.get("admin:storage.media.days")} }
                            }
                        }
                    },
                }
                if has_any {
                    div { class: "flex flex-wrap gap-2",
                        ActButton {
                            look: Look::Quiet,
                            text: texts.get(if is_busy() { "common:states.scanning" } else { what.preview() }),
                            is_off_limits: is_busy() || !is_sensible,
                            onclick: move |()| run.call(true),
                        }
                        ActButton {
                            look: Look::Danger,
                            text: texts.get(if is_busy() { what.running() } else { what.run() }),
                            is_off_limits: is_busy() || !is_previewed(),
                            onclick: move |()| run.call(false),
                        }
                    }
                }
                if let Some(cleanup) = result() {
                    Came { what, cleanup }
                }
            }
        }
    }
}

/// What a cleanup came to.
#[component]
fn Came(what: What, cleanup: Cleanup) -> Element {
    let texts = use_texts();
    let records = cleanup.deleted_attachment_records;
    let (color, title) = if cleanup.dry_run {
        (
            "bg-accent-amber/10 border border-accent-amber/30 text-accent-amber",
            "admin:storage.cleanup.previewResult",
        )
    } else {
        (
            "bg-status-online/10 border border-status-online/30 text-status-online",
            "admin:storage.cleanup.complete",
        )
    };
    let errors = cleanup.errors.len() as u64;
    rsx! {
        div { class: "p-2 rounded text-sm {color}",
            div { class: "font-medium mb-1", {texts.get(title)} }
            div {
                {summary(texts, what.found(), &cleanup)}
                if what == What::Unseen && records > 0 {
                    {texts.count("admin:storage.cleanup.staleRecords", records)}
                }
            }
            if let Some(first) = cleanup.errors.first() {
                div { class: "mt-1 text-txt-danger",
                    {texts.count_with("admin:storage.cleanup.errors", errors, &[("first", first)])}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::has_no_age(What::Unseen, "", true)]
    #[case(What::OldMedia, "90", true)]
    #[case::today(What::OldMedia, "0", false)]
    #[case::the_server_wants_whole_hours(What::Unfinished, "0.5", false)]
    #[case::nothing(What::Unfinished, "", false)]
    fn only_an_age_the_server_takes_can_be_asked_for(
        #[case] what: What,
        #[case] age: &str,
        #[case] expected: bool,
    ) {
        assert_eq!(what.is_sensible(whole(age)), expected);
    }

    #[test]
    fn every_kind_begins_with_an_age_that_can_be_asked_for() {
        for what in [What::Unseen, What::Unfinished, What::OldMedia] {
            assert!(what.is_sensible(whole(what.age())), "{what:?}");
        }
    }
}
