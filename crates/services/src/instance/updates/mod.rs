//! Whether there is a newer version of Veyvox.
//!
//! GitHub is asked when an admin's client asks and, where updates are installed without
//! anybody asking, every six hours. The question says what asks, never which instance or
//! which version. Whatever goes wrong, the admin still learns what runs here and why
//! nothing more is known.
//!
//! This program installs nothing itself: see [`updater`].

mod updater;
mod version;

use std::{
    cmp::Ordering,
    path::PathBuf,
    sync::Once,
    time::{Duration, Instant},
};

use reqwest::{
    Client, Response, StatusCode,
    header::{ACCEPT, USER_AGENT},
    redirect::Policy,
};
use serde_json::Value;
use tokio::sync::Mutex;
use veyvox_domain::ids::UserId;
use veyvox_protocol::{
    ErrorCode,
    admin::{
        Build, Channel, Release, Unknown, UpdateFailure, UpdateState, UpdateStatus, Updater,
        UpdaterState,
    },
};
use veyvox_store::rusqlite::Connection;

use self::{updater::Notes, version::Version};
use crate::{App, Failure, Result, clock};

const PATIENCE: Duration = Duration::from_secs(5);
/// How long an answer is good for.
const KEPT: Duration = Duration::from_hours(6);
/// How long none is. Long enough to leave a server alone that said "too often", short
/// enough to notice that the network is back.
const FAILURE_KEPT: Duration = Duration::from_mins(36);
/// How long an update waits for calls to end.
const WAITS_FOR_CALLS: Duration = Duration::from_hours(24);
/// Far more than a list of releases is: each describes all of its files, which makes about
/// 50 KB, and its notes.
const MAX_ANSWER: usize = 4 * 1024 * 1024;
const NAME: &str = "Veyvox";
const RELEASES: &str = "https://github.com/";
const RELEASE_PAGE: &str = "https://github.com/bernardokcosta/veyvox/releases/tag/";

/// What runs here, and how to find out about newer versions.
#[derive(Debug, Clone)]
pub struct ReleaseSettings {
    /// The version that runs.
    pub version: String,
    /// The commit it was built from, if that is known.
    pub commit: Option<String>,
    /// Where its source is.
    pub source_url: String,
    /// Whether to ask for newer versions at all.
    pub check: bool,
    /// How it was installed.
    pub channel: Channel,
    /// Where the newest release is described.
    pub newest: String,
    /// Where the last releases are, with those that are not finished. Asked instead by an
    /// instance that runs such a one.
    pub all: String,
    /// Where the updater writes.
    pub updater: PathBuf,
}

/// What GitHub said last. Held while it is asked, so that everybody who wants to know
/// meanwhile gets that answer.
#[derive(Default)]
pub(crate) struct Updates {
    last: Mutex<Option<Finding>>,
    /// Since when an update waits for calls to end.
    waiting: Mutex<Option<Instant>>,
}

#[derive(Debug, Clone)]
struct Finding {
    asked: Instant,
    checked_at: i64,
    release: Result<Release, Unknown>,
}

impl Finding {
    /// Whether it still answers a question from `now`.
    fn is_good(&self) -> bool {
        let kept = if self.release.is_ok() {
            KEPT
        } else {
            FAILURE_KEPT
        };
        self.asked.elapsed() < kept
    }
}

impl App {
    /// What runs here, and whether there is a newer one. `again` does not take what is
    /// known from before.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`. Not knowing is an answer, not an error.
    pub async fn update_status(&self, user_id: UserId, again: bool) -> Result<UpdateStatus> {
        self.require_admin(user_id)?;
        self.look_for_updates(again).await
    }

    /// Lets the updater install the newest version, and says how far it is.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `updater_missing`, `update_running` or, if there is no
    /// newer version or nobody knows, `update_not_needed`.
    pub async fn start_update(&self, user_id: UserId) -> Result<UpdateStatus> {
        self.require_admin(user_id)?;
        let status = self.look_for_updates(false).await?;
        match status.updater.state {
            UpdaterState::Missing => return Err(ErrorCode::UpdaterMissing.into()),
            UpdaterState::Requested | UpdaterState::Running => {
                return Err(ErrorCode::UpdateRunning.into());
            }
            UpdaterState::Ready | UpdaterState::Done | UpdaterState::Failed => {}
        }
        let version = newer(&status).ok_or(ErrorCode::UpdateNotNeeded)?;

        self.ask_updater(version).await?;
        self.look_for_updates(false).await
    }

    /// Installs a newer version if there is one, the admins want that, and nobody would be
    /// thrown out of a call. Called again and again.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with the database and the disk.
    pub async fn update_by_itself(&self) -> Result<()> {
        let is_wanted = self.settings.release.check && self.store.read(is_automatic).await?;
        if !is_wanted || self.notes().read().await.state == UpdaterState::Missing {
            return Ok(());
        }

        let status = self.look_for_updates(false).await?;
        let Some(version) = newer(&status).filter(|it| may_try(&status.updater, it, clock::now()))
        else {
            *self.updates.waiting.lock().await = None;
            return Ok(());
        };
        if self.voice.count() > 0 {
            let since = *self
                .updates
                .waiting
                .lock()
                .await
                .get_or_insert_with(Instant::now);
            if since.elapsed() < WAITS_FOR_CALLS {
                return Ok(());
            }
        }

        tracing::info!(version, "the updater is asked for the newest version");
        self.ask_updater(version).await
    }

    fn notes(&self) -> Notes {
        Notes::new(&self.settings.data, &self.settings.release.updater)
    }

    async fn ask_updater(&self, version: &str) -> Result<()> {
        *self.updates.waiting.lock().await = None;
        self.notes()
            .ask(version)
            .await
            .map_err(|error| Failure::Broken(error.to_string()))
    }

    async fn look_for_updates(&self, again: bool) -> Result<UpdateStatus> {
        let settings = &self.settings.release;
        let is_early = Version::read(&settings.version).is_some_and(|it| it.is_early());
        let finding = if settings.check {
            Some(self.updates.find(settings, is_early, again).await)
        } else {
            None
        };
        let checked_at = finding.as_ref().map(|finding| finding.checked_at);
        let release = finding.map_or(Err(Unknown::Disabled), |finding| finding.release);

        Ok(UpdateStatus {
            current: Build {
                version: settings.version.clone(),
                commit: settings.commit.clone(),
            },
            state: release.as_ref().map_or(UpdateState::Unknown, |release| {
                compare(&settings.version, &release.version)
            }),
            reason: release.as_ref().err().copied(),
            latest: release.ok(),
            checked_at,
            check_enabled: settings.check,
            channel: settings.channel,
            automatic: self.store.read(is_automatic).await?,
            updater: self.notes().read().await,
        })
    }
}

impl Updates {
    async fn find(&self, settings: &ReleaseSettings, is_early: bool, again: bool) -> Finding {
        let wanted = Instant::now();
        let mut last = self.last.lock().await;

        // Somebody else may have asked while this one waited.
        if let Some(finding) = last
            .as_ref()
            .filter(|finding| finding.asked >= wanted || (!again && finding.is_good()))
        {
            return finding.clone();
        }

        // From when the answer is there, so that whoever waited for it takes it.
        let checked_at = clock::now();
        let release = ask(settings, is_early).await;
        let finding = Finding {
            asked: Instant::now(),
            checked_at,
            release,
        };
        *last = Some(finding.clone());
        drop(last);
        finding
    }
}

/// Whether what admins decided is that updates are installed without anybody asking.
fn is_automatic(connection: &Connection) -> Result<bool> {
    let query = "SELECT auto_update FROM instance_settings";
    Ok(connection.query_row(query, [], |row| row.get(0))?)
}

/// The version to update to, if there is a newer one.
fn newer(status: &UpdateStatus) -> Option<&str> {
    let release = status.latest.as_ref()?;
    (status.state == UpdateState::UpdateAvailable).then_some(release.version.as_str())
}

/// Whether the updater should try this version without anybody asking. One that does not
/// work here is not tried again, and anything else not all the time.
fn may_try(updater: &Updater, version: &str, now: i64) -> bool {
    match updater.state {
        UpdaterState::Missing | UpdaterState::Requested | UpdaterState::Running => return false,
        UpdaterState::Ready | UpdaterState::Done | UpdaterState::Failed => {}
    }
    if updater.version.as_deref() != Some(version) {
        return true;
    }
    let is_hopeless = matches!(
        updater.reason,
        Some(UpdateFailure::Unhealthy | UpdateFailure::Pinned)
    );
    let since = now - updater.at.unwrap_or_default();
    !is_hopeless && u128::try_from(since).is_ok_and(|since| since >= KEPT.as_millis())
}

async fn ask(settings: &ReleaseSettings, is_early: bool) -> Result<Release, Unknown> {
    let address = if is_early {
        &settings.all
    } else {
        &settings.newest
    };
    let response = request(address).await.map_err(|error| {
        tracing::info!(%error, "the newest release cannot be looked up");
        Unknown::Unreachable
    })?;

    match response.status() {
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => return Err(Unknown::RateLimited),
        status if !status.is_success() => return Err(Unknown::Unreachable),
        _ => {}
    }
    let answer = body(response).await?;
    serde_json::from_slice(&answer)
        .ok()
        .and_then(|answer| {
            if is_early {
                read_newest(&answer)
            } else {
                read_release(&answer).filter(|_| answer["prerelease"] != true)
            }
        })
        .ok_or(Unknown::Unparseable)
}

async fn request(address: &str) -> reqwest::Result<Response> {
    static PROVIDER: Once = Once::new();
    PROVIDER.call_once(|| {
        #[expect(
            deprecated,
            reason = "the other provider is a C library that needs a C toolchain to build"
        )]
        let provider = rustls::crypto::ring::default_provider();
        // An error only says that there is one already.
        let _ = provider.install_default();
    });

    // Made for each question, because there are a few of them in a day.
    Client::builder()
        .redirect(Policy::none())
        .timeout(PATIENCE)
        .build()?
        .get(address)
        .header(ACCEPT, "application/vnd.github+json")
        .header(USER_AGENT, NAME)
        .send()
        .await
}

async fn body(mut response: Response) -> Result<Vec<u8>, Unknown> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Unknown::Unreachable)? {
        if body.len() + chunk.len() > MAX_ANSWER {
            tracing::warn!("what GitHub says about releases does not end");
            return Err(Unknown::Unparseable);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The newest of the releases in a list, whether it is finished or not.
fn read_newest(answer: &Value) -> Option<Release> {
    let releases = answer.as_array()?.iter().filter_map(read_release);
    releases.max_by_key(|release| Version::read(&release.version))
}

/// A release as GitHub describes it. One that nobody can see yet is none.
fn read_release(answer: &Value) -> Option<Release> {
    if answer["draft"] == true {
        return None;
    }

    let tag = answer["tag_name"].as_str()?.trim();
    let version = tag.strip_prefix('v').unwrap_or(tag);
    Version::read(version)?;

    // The panel shows it as a link, so it has to lead where it says.
    let url = answer["html_url"]
        .as_str()
        .filter(|url| url.starts_with(RELEASES))
        .map_or_else(|| format!("{RELEASE_PAGE}{tag}"), str::to_owned);
    Some(Release {
        version: version.to_owned(),
        url,
        published_at: answer["published_at"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    })
}

fn compare(current: &str, newest: &str) -> UpdateState {
    let versions = Version::read(current).zip(Version::read(newest));
    match versions.map(|(current, newest)| current.cmp(&newest)) {
        Some(Ordering::Less) => UpdateState::UpdateAvailable,
        Some(_) => UpdateState::UpToDate,
        None => UpdateState::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_release_is_read_as_github_describes_it() {
        let release = read_release(&json!({
            "tag_name": "v1.0.4",
            "html_url": "https://github.com/bernardokcosta/veyvox/releases/tag/v1.0.4",
            "published_at": "2026-09-03T11:00:00Z",
            "draft": false,
            "prerelease": false,
        }));

        assert_eq!(
            release,
            Some(Release {
                version: "1.0.4".to_owned(),
                url: "https://github.com/bernardokcosta/veyvox/releases/tag/v1.0.4".to_owned(),
                published_at: "2026-09-03T11:00:00Z".to_owned(),
            })
        );
    }

    #[rstest]
    #[case::a_draft(json!({ "tag_name": "v1.0.5", "draft": true }))]
    #[case::no_version(json!({ "tag_name": "nightly" }))]
    #[case::half_a_version(json!({ "tag_name": "v1.0" }))]
    #[case::no_tag(json!({}))]
    #[case::a_text(json!("v1.0.4"))]
    fn what_nobody_should_update_to_is_no_release(#[case] answer: Value) {
        assert_eq!(read_release(&answer), None);
    }

    #[test]
    fn the_newest_of_a_list_is_found_wherever_it_is() {
        let list = json!([
            { "tag_name": "v1.18.7" },
            { "tag_name": "v1.19.0-beta-4", "prerelease": true },
            { "tag_name": "v1.19.0-beta-10", "prerelease": true },
            { "tag_name": "v1.20.0", "draft": true },
            { "tag_name": "nightly" },
        ]);

        let newest = read_newest(&list).map(|release| release.version);

        assert_eq!(newest.as_deref(), Some("1.19.0-beta-10"));
        assert_eq!(read_newest(&json!([])), None);
        assert_eq!(read_newest(&json!({ "tag_name": "v1.18.7" })), None);
    }

    #[rstest]
    #[case::the_first_time(UpdaterState::Ready, None, None, 0, true)]
    #[case::another_version(
        UpdaterState::Failed,
        Some("2.0.9"),
        Some(UpdateFailure::Unhealthy),
        0,
        true
    )]
    #[case::does_not_work_here(
        UpdaterState::Failed,
        Some("2.1.0"),
        Some(UpdateFailure::Unhealthy),
        99,
        false
    )]
    #[case::kept_on_a_version(
        UpdaterState::Failed,
        Some("2.1.0"),
        Some(UpdateFailure::Pinned),
        99,
        false
    )]
    #[case::a_moment_ago(
        UpdaterState::Failed,
        Some("2.1.0"),
        Some(UpdateFailure::Download),
        1,
        false
    )]
    #[case::a_while_ago(
        UpdaterState::Failed,
        Some("2.1.0"),
        Some(UpdateFailure::Download),
        6,
        true
    )]
    #[case::works_on_it(UpdaterState::Running, Some("2.1.0"), None, 0, false)]
    #[case::nobody_there(UpdaterState::Missing, None, None, 0, false)]
    fn a_version_is_tried_again_only_if_that_can_help(
        #[case] state: UpdaterState,
        #[case] version: Option<&str>,
        #[case] reason: Option<UpdateFailure>,
        #[case] hours_ago: i64,
        #[case] expected: bool,
    ) {
        const HOUR_MS: i64 = 3_600_000;
        let updater = Updater {
            state,
            reason,
            version: version.map(str::to_owned),
            at: Some(0),
        };

        assert_eq!(may_try(&updater, "2.1.0", hours_ago * HOUR_MS), expected);
    }

    #[test]
    fn a_link_that_leads_elsewhere_is_replaced() {
        let release = read_release(&json!({
            "tag_name": "v1.0.4",
            "html_url": "https://github.com.example.com/phish",
        }));

        let release = release.unwrap();
        assert_eq!(release.url, format!("{RELEASE_PAGE}v1.0.4"));
        assert_eq!(release.published_at, "");
    }

    #[rstest]
    #[case("1.0.9", "1.0.10", UpdateState::UpdateAvailable)]
    #[case("1.9.0", "1.10.0", UpdateState::UpdateAvailable)]
    #[case("1.0.4", "1.0.4", UpdateState::UpToDate)]
    #[case::ahead("2.0.0", "1.9.9", UpdateState::UpToDate)]
    #[case::a_beta_of_it("1.5.0-beta-1", "1.5.0", UpdateState::UpdateAvailable)]
    #[case::a_beta_of_the_next("1.5.0-beta-1", "1.4.9", UpdateState::UpToDate)]
    #[case::the_next_beta("1.5.0-beta-1", "1.5.0-beta-2", UpdateState::UpdateAvailable)]
    #[case::a_name("nightly", "1.0.4", UpdateState::Unknown)]
    #[case::half_a_version("1.0", "1.0.4", UpdateState::Unknown)]
    fn versions_are_compared_as_numbers(
        #[case] current: &str,
        #[case] newest: &str,
        #[case] expected: UpdateState,
    ) {
        assert_eq!(compare(current, newest), expected);
    }
}
