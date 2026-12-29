//! The pictures of one upload, from when somebody chooses them until the server has them.

use veyvox_client::{api::Failure, files::Outbound};
use veyvox_domain::stickers::MAX_STICKER_BATCH;
use veyvox_protocol::ErrorCode;

use crate::{
    stickers::{Unfit, check, name_of},
    texts::Texts,
};

/// A picture that waits to be sent.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Waiting {
    pub(super) id: u64,
    pub(super) file: Outbound,
    pub(super) name: String,
    /// A small one of it. Without it the picture is not read yet, or cannot be.
    pub(super) preview: Option<String>,
    /// Why the server did not take it.
    pub(super) problem: Option<String>,
}

/// Why files do not become a part of the upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotTaken {
    Unfit(Unfit),
    /// Not more than this at once.
    Batch(usize),
    /// Not more than this fit into the collection.
    Room(usize),
}

impl NotTaken {
    pub(super) fn text(self, texts: Texts, max_mb: u64) -> String {
        match self {
            Self::Unfit(unfit) => unfit.text(texts, max_mb),
            Self::Batch(most) => texts.count("chat:stickers.batchLimit", most as u64),
            Self::Room(most) => texts.count("chat:stickers.capacityLimit", most as u64),
        }
    }
}

/// Whether files can be sent when there is a number of others already. All of them, or none.
pub(super) fn take(files: &[Outbound], others: usize, room: usize) -> Result<(), NotTaken> {
    for file in files {
        check(file).map_err(NotTaken::Unfit)?;
    }
    let most = room.min(MAX_STICKER_BATCH);
    if others + files.len() <= most {
        Ok(())
    } else if most < MAX_STICKER_BATCH {
        Err(NotTaken::Room(most))
    } else {
        Err(NotTaken::Batch(most))
    }
}

impl Waiting {
    pub(super) fn new(id: u64, file: Outbound) -> Self {
        Self {
            id,
            name: name_of(&file.name),
            file,
            preview: None,
            problem: None,
        }
    }

    fn is_ready(&self) -> bool {
        self.preview.is_some() && !self.name.trim().is_empty()
    }
}

/// Whether there is something to send, and all of it can be.
pub(super) fn is_ready(waiting: &[Waiting]) -> bool {
    !waiting.is_empty() && waiting.iter().all(Waiting::is_ready)
}

/// Whether the same would be said about every other picture too.
pub(super) fn is_for_all(failure: &Failure) -> bool {
    match failure {
        Failure::Refused(refusal) => {
            refusal.status == 429 || refusal.code == Some(ErrorCode::StickerCollectionFull)
        }
        Failure::Unreachable | Failure::Unreadable => false,
    }
}

/// How an upload ended.
#[derive(Debug, Default)]
pub(super) struct Outcome {
    /// What the server has now.
    pub(super) taken: Vec<u64>,
    pub(super) refused: Vec<(u64, String)>,
    /// Why the rest was not sent.
    pub(super) stopped: Option<String>,
}

impl Outcome {
    pub(super) const fn is_whole(&self) -> bool {
        self.refused.is_empty() && self.stopped.is_none()
    }

    /// Keeps only what still has to be sent, with what was said about it.
    pub(super) fn leave(&self, waiting: &mut Vec<Waiting>) {
        waiting.retain(|it| !self.taken.contains(&it.id));
        for it in waiting {
            let refusal = self.refused.iter().find(|(id, _)| *id == it.id);
            it.problem = refusal.map(|(_, why)| why.clone());
        }
    }

    /// What is said about all of it.
    pub(super) fn problem(&self, texts: Texts) -> Option<String> {
        if self.stopped.is_some() {
            return self.stopped.clone();
        }
        match self.refused.as_slice() {
            [] => None,
            [(_, why)] if self.taken.is_empty() => Some(why.clone()),
            refused => Some(texts.count("chat:stickers.batchFailed", refused.len() as u64)),
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_client::{api::Refusal, files::Content};

    use super::*;

    fn file(name: &str) -> Outbound {
        Outbound {
            name: name.to_owned(),
            size: 1,
            content: Content::File(name.into()),
        }
    }

    fn files(count: usize) -> Vec<Outbound> {
        vec![file("cat.png"); count]
    }

    fn refused(status: u16, code: ErrorCode) -> Failure {
        Failure::Refused(Refusal {
            status,
            code: Some(code),
            details: [].into(),
            retry_after: None,
        })
    }

    #[rstest]
    #[case::a_whole_batch(20, 0, 200, Ok(()))]
    #[case::too_many_at_once(21, 0, 200, Err(NotTaken::Batch(20)))]
    #[case::too_many_with_the_others(3, 18, 200, Err(NotTaken::Batch(20)))]
    #[case::the_last_ones(3, 0, 3, Ok(()))]
    #[case::no_room(4, 0, 3, Err(NotTaken::Room(3)))]
    #[case::full(1, 0, 0, Err(NotTaken::Room(0)))]
    fn as_many_can_be_sent_as_there_is_room_for(
        #[case] count: usize,
        #[case] others: usize,
        #[case] room: usize,
        #[case] expected: Result<(), NotTaken>,
    ) {
        assert_eq!(take(&files(count), others, room), expected);
    }

    #[test]
    fn one_file_that_is_no_picture_keeps_all_out() {
        let files = [file("cat.png"), file("cat.txt")];
        let refusal = take(&files, 0, 200);
        assert_eq!(refusal, Err(NotTaken::Unfit(Unfit::Kind)));
    }

    #[test]
    fn nothing_is_sent_until_each_picture_is_read_and_has_a_name() {
        let mut waiting = vec![Waiting::new(1, file("cat.png"))];
        assert!(!is_ready(&[]));
        assert!(!is_ready(&waiting));

        waiting[0].preview = Some("data:".to_owned());
        assert!(is_ready(&waiting));

        waiting[0].name = "  ".to_owned();
        assert!(!is_ready(&waiting));
    }

    #[test]
    fn a_full_collection_and_too_much_at_once_stop_the_rest() {
        assert!(is_for_all(&refused(409, ErrorCode::StickerCollectionFull)));
        assert!(is_for_all(&refused(429, ErrorCode::RateLimited)));
        assert!(!is_for_all(&refused(400, ErrorCode::StickerInvalidImage)));
        assert!(!is_for_all(&Failure::Unreachable));
    }

    #[test]
    fn what_was_refused_stays_with_the_reason() {
        let mut waiting: Vec<_> = (1..=3)
            .map(|id| Waiting::new(id, file("cat.png")))
            .collect();
        waiting[2].problem = Some("from before".to_owned());
        let outcome = Outcome {
            taken: vec![1],
            refused: vec![(2, "no".to_owned())],
            stopped: None,
        };

        assert!(!outcome.is_whole());
        outcome.leave(&mut waiting);
        let left: Vec<_> = waiting
            .iter()
            .map(|it| (it.id, it.problem.as_deref()))
            .collect();
        assert_eq!(left, [(2, Some("no")), (3, None)]);
    }
}
