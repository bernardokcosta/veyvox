//! What went wrong lately, for an admin: the end of the log, with the same thing counted
//! instead of listed.

use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read as _, Seek as _, SeekFrom},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use veyvox_protocol::admin::{FailureKind, KnownFailure, KnownFailures};

use super::segments;

/// How much of the end of the log is read. That is some ten thousand records.
const LOOKED_AT: u64 = 4 * 1024 * 1024;
const MAX_FAILURES: usize = 100;
const ERROR: &str = "error";
const INFO: &str = "info";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    received_at: i64,
    count: Option<u64>,
    #[serde(flatten)]
    kind: FailureKind,
}

/// What the log in this directory says.
///
/// # Errors
///
/// Fails if it cannot be read.
pub(super) fn known(directory: &Path) -> io::Result<KnownFailures> {
    let mut known: HashMap<FailureKind, KnownFailure> = HashMap::new();
    let mut left = LOOKED_AT;
    let files = segments::files_of(directory)?;
    for file in files.into_iter().rev() {
        let text = end_of(file, left)?;
        left = left.saturating_sub(text.len() as u64);
        for line in text.split(|byte| *byte == b'\n') {
            // The first one can be half a line, and the last one is still being written.
            let Ok(line) = serde_json::from_slice::<Line>(line) else {
                continue;
            };
            if line.kind.level != INFO {
                add(&mut known, line);
            }
        }
        if left == 0 {
            break;
        }
    }

    let mut failures: Vec<_> = known.into_values().collect();
    failures.sort_by_key(|it| (it.kind.level != ERROR, std::cmp::Reverse(it.last_at)));
    failures.truncate(MAX_FAILURES);
    Ok(KnownFailures { failures })
}

fn add(known: &mut HashMap<FailureKind, KnownFailure>, line: Line) {
    let count = line.count.unwrap_or(1).max(1);
    let at = line.received_at;
    let entry = known
        .entry(line.kind)
        .or_insert_with_key(|kind| KnownFailure {
            kind: kind.clone(),
            count: 0,
            first_at: at,
            last_at: at,
        });
    entry.count = entry.count.saturating_add(count);
    entry.first_at = entry.first_at.min(at);
    entry.last_at = entry.last_at.max(at);
}

fn end_of(path: PathBuf, most: u64) -> io::Result<Vec<u8>> {
    let mut file = match File::open(path) {
        // The oldest one can go at any moment.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        file => file?,
    };
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(most)))?;
    let mut text = Vec::new();
    file.take(most).read_to_end(&mut text)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    fn log(number: u64, lines: &[serde_json::Value], directory: &TempDir) {
        let lines: Vec<_> = lines.iter().map(ToString::to_string).collect();
        let name = format!("diagnostics-{number:015}.jsonl");
        fs::write(directory.path().join(name), lines.join("\n") + "\n").unwrap();
    }

    fn failure(at: i64, level: &str, status: i64) -> serde_json::Value {
        json!({
            "receivedAt": at, "source": "client", "event": "api-failed", "subsystem": "api",
            "level": level, "status": status,
        })
    }

    #[test]
    fn the_same_failure_is_counted_over_all_files() {
        let directory = TempDir::new().unwrap();
        let mut often = failure(30, "error", 500);
        often["count"] = json!(4);
        log(0, &[failure(10, "error", 500)], &directory);
        log(1, &[often, failure(20, "error", 502)], &directory);

        let failures = known(directory.path()).unwrap().failures;

        let found: Vec<_> = failures
            .iter()
            .map(|it| (it.kind.status, it.count, it.first_at, it.last_at))
            .collect();
        assert_eq!(found, [(Some(500), 5, 10, 30), (Some(502), 1, 20, 20)]);
    }

    #[test]
    fn errors_come_before_warnings_and_news_are_left_out() {
        let directory = TempDir::new().unwrap();
        let lines = [
            failure(1, "error", 500),
            failure(2, "warning", 404),
            failure(3, "info", 200),
        ];
        log(0, &lines, &directory);

        let failures = known(directory.path()).unwrap().failures;

        let levels: Vec<_> = failures.iter().map(|it| it.kind.level.as_str()).collect();
        assert_eq!(levels, ["error", "warning"]);
    }

    #[test]
    fn half_a_line_is_no_failure() {
        let directory = TempDir::new().unwrap();
        let name = directory.path().join("diagnostics-000000000000000.jsonl");
        let whole = failure(1, "error", 500);
        fs::write(name, format!("\"level\":\"error\"}}\n{whole}\n{{\"rec")).unwrap();

        assert_eq!(known(directory.path()).unwrap().failures.len(), 1);
    }

    #[test]
    fn a_log_that_is_not_there_says_nothing() {
        let directory = TempDir::new().unwrap();

        let known = known(&directory.path().join("none")).unwrap();

        assert_eq!(known, KnownFailures::default());
    }
}
