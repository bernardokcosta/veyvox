use dioxus::prelude::*;
use veyvox_locale::DateStyle;
use veyvox_protocol::{ServerTerms, VEYVOX_TERMS};

use crate::texts::{Texts, use_texts};

/// When the terms of Veyvox were last changed: 30 December 2026, at noon.
const CHANGED_MS: i64 = 1_798_632_000_000;

/// A heading and what stands below it.
type Chapter = (&'static str, &'static str);

const TERMS_OF_USE: [Chapter; 9] = [
    ("legal:terms.about.title", "legal:terms.about.text"),
    ("legal:terms.adults.title", "legal:terms.adults.text"),
    ("legal:terms.rules.title", "legal:terms.rules.text"),
    ("legal:terms.stance.title", "legal:terms.stance.text"),
    (
        "legal:terms.responsibility.title",
        "legal:terms.responsibility.text",
    ),
    ("legal:terms.warranty.title", "legal:terms.warranty.text"),
    ("legal:terms.liability.title", "legal:terms.liability.text"),
    ("legal:terms.licence.title", "legal:terms.licence.text"),
    ("legal:terms.changes.title", "legal:terms.changes.text"),
];

const PRIVACY_POLICY: [Chapter; 9] = [
    ("legal:privacy.summary.title", "legal:privacy.summary.text"),
    ("legal:privacy.server.title", "legal:privacy.server.text"),
    ("legal:privacy.access.title", "legal:privacy.access.text"),
    (
        "legal:privacy.activity.title",
        "legal:privacy.activity.text",
    ),
    ("legal:privacy.reports.title", "legal:privacy.reports.text"),
    ("legal:privacy.others.title", "legal:privacy.others.text"),
    ("legal:privacy.device.title", "legal:privacy.device.text"),
    ("legal:privacy.rights.title", "legal:privacy.rights.text"),
    ("legal:privacy.contact.title", "legal:privacy.contact.text"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    TermsOfUse,
    PrivacyPolicy,
}

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Self::TermsOfUse => "legal:documents.termsOfUse",
            Self::PrivacyPolicy => "legal:documents.privacyPolicy",
        }
    }

    const fn chapters(self) -> &'static [Chapter] {
        match self {
            Self::TermsOfUse => &TERMS_OF_USE,
            Self::PrivacyPolicy => &PRIVACY_POLICY,
        }
    }

    fn of(self, server: &ServerTerms) -> Option<&String> {
        match self {
            Self::TermsOfUse => server.terms_of_use.as_ref(),
            Self::PrivacyPolicy => server.privacy_policy.as_ref(),
        }
    }
}

const KINDS: [Kind; 2] = [Kind::TermsOfUse, Kind::PrivacyPolicy];

/// Which document it is, for whoever cannot see where it stands.
fn name_of(texts: Texts, owner: &str, kind: &str) -> String {
    format!("{owner}: {}", texts.get(kind))
}

/// The terms of Veyvox and of the server, one at a time.
#[component]
pub(crate) fn Documents(
    /// What the server has besides those of Veyvox.
    server: ServerTerms,
    /// What the server is called here.
    server_name: String,
    /// How high the text is, or as high as it needs.
    #[props(default)]
    class: String,
) -> Element {
    let texts = use_texts();
    // Whether it is one of the server, and which.
    let mut open = use_signal(|| (false, Kind::TermsOfUse));
    let has_any = KINDS.iter().any(|kind| kind.of(&server).is_some());
    let (is_of_server, kind) = open();
    let own = kind.of(&server).filter(|_| is_of_server).cloned();
    let owners = [(false, texts.get("common:appName")), (true, server_name)];
    rsx! {
        for (is_server , owner) in owners.into_iter().filter(|(is_server, _)| has_any || !is_server) {
            div {
                key: "{is_server}",
                role: "group",
                "aria-label": "{owner}",
                class: "flex flex-wrap items-center gap-2 mb-2",
                if has_any {
                    span { class: "text-xs font-semibold text-txt-tertiary truncate max-w-full", dir: "auto", {owner.clone()} }
                }
                for one in KINDS.into_iter().filter(|kind| !is_server || kind.of(&server).is_some()) {
                    button {
                        key: "{one:?}",
                        r#type: "button",
                        "aria-pressed": "{open() == (is_server, one)}",
                        "aria-label": name_of(texts, &owner, one.name()),
                        class: "document-tab px-3 py-1 text-xs font-medium rounded-full transition-colors touch:min-h-10",
                        class: if open() == (is_server, one) { "bg-accent-primary text-white" } else { "bg-tint/[0.06] text-txt-secondary hover:bg-tint/[0.1]" },
                        onclick: move |_| open.set((is_server, one)),
                        {texts.get(one.name())}
                    }
                }
            }
        }
        // Another one begins at its top.
        for document in [open()] {
            div {
                key: "{document:?}",
                class: "document-text rounded-lg bg-tint/[0.02] border border-tint/[0.06] p-4 text-sm text-txt-secondary leading-relaxed {class}",
                if let Some(text) = own.clone() {
                    div { class: "whitespace-pre-line break-words", dir: "auto", {text} }
                } else {
                    p { class: "text-xs text-txt-tertiary",
                        {
                            texts.fill(
                                "legal:version",
                                &[
                                    ("version", &VEYVOX_TERMS),
                                    ("date", &texts.date(CHANGED_MS, DateStyle::Long)),
                                ],
                            )
                        }
                    }
                    for (title , text) in kind.chapters() {
                        h3 { class: "text-sm font-semibold text-txt-primary mt-4 mb-1", {texts.get(title)} }
                        div { class: "whitespace-pre-line break-words", {texts.get(text)} }
                    }
                }
            }
        }
    }
}
