//! What somebody began to write, in every conversation.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use veyvox_client::time::sleep;
use veyvox_client::{
    Origin,
    world::{history::Shared, outbox::UploadId},
};
use veyvox_domain::ids::{ConversationId, UserId};

use super::mentions::mention_of;
use crate::own::{named, use_own};

const NAME: &str = "drafts";
/// Somebody who types is not written down with every letter.
const SAVE_AFTER: Duration = Duration::from_millis(500);

/// What is in the field of one conversation.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Draft {
    /// As it is sent: `<@1>` for a mention.
    pub(super) text: String,
    pub(super) reply_to: Option<Shared>,
    /// What goes with it, on its way already.
    pub(super) files: Vec<UploadId>,
}

/// A draft, as it is written down.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    text: String,
    files: Vec<UploadId>,
}

/// The drafts of every conversation.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Drafts(Signal<BTreeMap<ConversationId, Draft>>);

impl Drafts {
    pub(super) fn read(self, id: ConversationId) -> Draft {
        self.0.read().get(&id).cloned().unwrap_or_default()
    }

    pub(super) fn peek(self, id: ConversationId) -> Draft {
        self.0.peek().get(&id).cloned().unwrap_or_default()
    }

    pub(super) fn write(mut self, id: ConversationId, text: String) {
        self.0.write().entry(id).or_default().text = text;
    }

    /// Puts something below what is in a field already.
    pub(super) fn add(mut self, id: ConversationId, text: &str) {
        let mut drafts = self.0.write();
        add_below(&mut drafts.entry(id).or_default().text, text);
    }

    /// Mentions somebody at the end of a field.
    pub(super) fn mention(mut self, id: ConversationId, user: UserId) {
        let mut drafts = self.0.write();
        add_mention(&mut drafts.entry(id).or_default().text, user);
    }

    pub(super) fn reply_to(mut self, id: ConversationId, message: Option<Shared>) {
        self.0.write().entry(id).or_default().reply_to = message;
    }

    pub(super) fn attach(mut self, id: ConversationId, file: UploadId) {
        self.0.write().entry(id).or_default().files.push(file);
    }

    pub(super) fn detach(mut self, id: ConversationId, file: UploadId) {
        let mut drafts = self.0.write();
        drafts.entry(id).or_default().files.retain(|it| *it != file);
    }

    /// The files of all drafts.
    pub(crate) fn files(self) -> BTreeSet<UploadId> {
        let drafts = self.0.peek();
        drafts.values().flat_map(|it| &it.files).copied().collect()
    }

    /// Empties a field, and returns what was in it.
    pub(super) fn take(mut self, id: ConversationId) -> Draft {
        self.0.write().remove(&id).unwrap_or_default()
    }
}

/// The name and the text under which [`Host::load`](crate::Host::load) finds drafts that
/// somebody began elsewhere: what is in the field of each conversation.
#[must_use]
pub(crate) fn adopted_drafts(
    server: &Origin,
    user: UserId,
    texts: BTreeMap<ConversationId, String>,
) -> Option<(String, String)> {
    let kept: BTreeMap<_, _> = texts
        .into_iter()
        .map(|(id, text)| {
            (
                id,
                Kept {
                    text,
                    files: Vec::new(),
                },
            )
        })
        .collect();
    let text = serde_json::to_string(&kept).ok()?;
    Some((named(NAME, server, user), text))
}

/// The drafts of this account, for everything below. They are written down.
pub(crate) fn use_kept_drafts() -> Drafts {
    let own = use_own();
    let before = own.clone();
    let drafts = use_context_provider(|| {
        let kept: BTreeMap<ConversationId, Kept> = before.load(NAME).unwrap_or_default();
        let drafts = kept.into_iter().map(|(id, Kept { text, files })| {
            let reply_to = None;
            (
                id,
                Draft {
                    text,
                    reply_to,
                    files,
                },
            )
        });
        Drafts(Signal::new(drafts.collect()))
    });
    use_resource(move || {
        let kept: BTreeMap<ConversationId, Kept> = drafts
            .0
            .read()
            .iter()
            .filter(|(_, draft)| !draft.text.trim().is_empty() || !draft.files.is_empty())
            .map(|(id, draft)| {
                let (text, files) = (draft.text.clone(), draft.files.clone());
                (*id, Kept { text, files })
            })
            .collect();
        let own = own.clone();
        async move {
            sleep(SAVE_AFTER).await;
            own.save(NAME, &kept);
        }
    });
    drafts
}

fn add_below(text: &mut String, more: &str) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(more);
}

/// As if somebody had picked them from the list.
fn add_mention(text: &mut String, user: UserId) {
    if !text.is_empty() && !text.ends_with(char::is_whitespace) {
        text.push(' ');
    }
    text.push_str(&mention_of(user));
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("", "<@7> ")]
    #[case("hi", "hi <@7> ")]
    #[case("hi ", "hi <@7> ")]
    #[case("hi\n", "hi\n<@7> ")]
    fn a_mention_stands_apart_from_the_words_before_it(#[case] before: &str, #[case] after: &str) {
        let mut text = before.to_owned();
        add_mention(&mut text, UserId::new(7));
        assert_eq!(text, after);
    }

    #[rstest]
    #[case("", "new")]
    #[case("before", "before\nnew")]
    #[case("before\n", "before\nnew")]
    fn what_another_app_hands_over_does_not_replace_a_draft(
        #[case] before: &str,
        #[case] after: &str,
    ) {
        let mut text = before.to_owned();
        add_below(&mut text, "new");
        assert_eq!(text, after);
    }

    #[test]
    fn drafts_from_elsewhere_are_kept_like_those_from_here() {
        let server: Origin = "https://example.com".parse().unwrap();
        let texts = BTreeMap::from([(ConversationId::new(5), "hi <@1>".to_owned())]);

        let (name, text) = adopted_drafts(&server, UserId::new(1), texts).unwrap();

        assert_eq!(name, "drafts-https_3a_2f_2fexample.com-1");
        let kept: BTreeMap<ConversationId, Kept> = serde_json::from_str(&text).unwrap();
        let expected = Kept {
            text: "hi <@1>".to_owned(),
            files: Vec::new(),
        };
        assert_eq!(kept, BTreeMap::from([(ConversationId::new(5), expected)]));
    }
}
