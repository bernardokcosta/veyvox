//! The program beside the container that installs updates, `scripts/ops/updater.sh`.
//!
//! This server cannot control Docker, on purpose. It leaves a file that says that somebody
//! wants an update, and reads what the updater writes about it in a directory where only
//! the updater can write. The updater finds out by itself what the newest version is, so
//! whoever took over this server could at most ask for that one.

use std::{
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use veyvox_protocol::admin::{UpdateFailure, Updater, UpdaterState};

use crate::clock;

/// Makes the updater start. It has nothing in it.
const REQUEST: &str = "update-request";
/// What was asked for last. The updater never reads it.
const ASKED: &str = "update-asked.json";
const STATUS: &str = "status.json";

const MINUTE_MS: i64 = 60_000;
/// The updater starts at once, or something is wrong with it.
const ANSWER_MS: i64 = MINUTE_MS;
/// Longer than building the image takes on a slow machine.
const LONGEST_MS: i64 = 180 * MINUTE_MS;

/// Where it and this server leave notes for each other.
#[derive(Debug, Clone)]
pub(super) struct Notes {
    /// Where this server writes.
    data: PathBuf,
    /// Where the updater writes.
    updater: PathBuf,
}

/// What the updater wrote.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Written {
    state: Stage,
    reason: Option<UpdateFailure>,
    /// When, in milliseconds.
    at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Stage {
    Ready,
    Running,
    Done,
    Failed,
}

/// What was asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Asked {
    version: String,
    at: i64,
}

impl Notes {
    pub(super) fn new(data: &Path, updater: &Path) -> Self {
        Self {
            data: data.to_owned(),
            updater: updater.to_owned(),
        }
    }

    /// What the updater does now, or did last.
    pub(super) async fn read(&self) -> Updater {
        let written = read(&self.updater.join(STATUS)).await;
        let asked = read(&self.data.join(ASKED)).await;
        let is_waiting = tokio::fs::try_exists(self.data.join(REQUEST))
            .await
            .unwrap_or_default();
        judge(written, asked, is_waiting, clock::now())
    }

    /// Asks for an update to `version`.
    pub(super) async fn ask(&self, version: &str) -> io::Result<()> {
        let asked = Asked {
            version: version.to_owned(),
            at: clock::now(),
        };
        // First, so that the updater never works on something nobody noted.
        tokio::fs::write(self.data.join(ASKED), serde_json::to_vec(&asked)?).await?;
        tokio::fs::write(self.data.join(REQUEST), []).await
    }
}

/// What is not there, or is not what it should be, is nothing.
async fn read<Note: for<'note> Deserialize<'note>>(path: &Path) -> Option<Note> {
    let text = tokio::fs::read(path).await.ok()?;
    serde_json::from_slice(&text).ok()
}

fn judge(written: Option<Written>, asked: Option<Asked>, is_waiting: bool, now: i64) -> Updater {
    let Some(written) = written else {
        return Updater::default();
    };

    let asked_at = asked.as_ref().map_or(0, |asked| asked.at);
    let (state, reason, at) = match written.state {
        Stage::Running if now - written.at > LONGEST_MS => {
            (UpdaterState::Failed, Some(UpdateFailure::Other), written.at)
        }
        Stage::Running => (UpdaterState::Running, None, written.at),
        _ if is_waiting && now - asked_at > ANSWER_MS => (
            UpdaterState::Failed,
            Some(UpdateFailure::NoAnswer),
            asked_at,
        ),
        _ if is_waiting => (UpdaterState::Requested, None, asked_at),
        Stage::Ready => (UpdaterState::Ready, None, written.at),
        Stage::Done => (UpdaterState::Done, None, written.at),
        Stage::Failed => (
            UpdaterState::Failed,
            Some(written.reason.unwrap_or(UpdateFailure::Other)),
            written.at,
        ),
    };
    Updater {
        state,
        reason,
        version: asked.map(|asked| asked.version),
        at: Some(at),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const NOW: i64 = 1_000 * MINUTE_MS;

    fn written(state: Stage, minutes_ago: i64) -> Written {
        Written {
            state,
            reason: (state == Stage::Failed).then_some(UpdateFailure::Unhealthy),
            at: NOW - minutes_ago * MINUTE_MS,
        }
    }

    fn asked(minutes_ago: i64) -> Asked {
        Asked {
            version: "2.1.0".to_owned(),
            at: NOW - minutes_ago * MINUTE_MS,
        }
    }

    #[rstest]
    #[case::nothing_to_do(Stage::Ready, 9, false, UpdaterState::Ready, None)]
    #[case::just_asked(Stage::Ready, 0, true, UpdaterState::Requested, None)]
    #[case::asked_again(Stage::Failed, 0, true, UpdaterState::Requested, None)]
    #[case::nobody_there(
        Stage::Ready,
        2,
        true,
        UpdaterState::Failed,
        Some(UpdateFailure::NoAnswer)
    )]
    #[case::works(Stage::Running, 9, false, UpdaterState::Running, None)]
    #[case::works_already(Stage::Running, 9, true, UpdaterState::Running, None)]
    #[case::is_done(Stage::Done, 9, false, UpdaterState::Done, None)]
    #[case::went_wrong(
        Stage::Failed,
        9,
        false,
        UpdaterState::Failed,
        Some(UpdateFailure::Unhealthy)
    )]
    fn the_notes_say_how_far_it_is(
        #[case] stage: Stage,
        #[case] asked_minutes_ago: i64,
        #[case] is_waiting: bool,
        #[case] state: UpdaterState,
        #[case] reason: Option<UpdateFailure>,
    ) {
        let found = judge(
            Some(written(stage, 5)),
            Some(asked(asked_minutes_ago)),
            is_waiting,
            NOW,
        );

        assert_eq!((found.state, found.reason), (state, reason));
        assert_eq!(found.version.as_deref(), Some("2.1.0"));
    }

    #[test]
    fn one_that_runs_for_hours_was_interrupted() {
        let found = judge(Some(written(Stage::Running, 181)), None, false, NOW);

        assert_eq!(found.state, UpdaterState::Failed);
        assert_eq!(found.reason, Some(UpdateFailure::Other));
    }

    #[test]
    fn without_its_notes_there_is_no_updater() {
        let found = judge(None, Some(asked(0)), true, NOW);

        assert_eq!(found.state, UpdaterState::Missing);
    }
}
