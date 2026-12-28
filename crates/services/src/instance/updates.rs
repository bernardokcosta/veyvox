//! Whether there is a newer version of Veyvox.
//!
//! Nothing here runs by itself: GitHub is asked only when an admin's client asks, and
//! not again for hours. The question says what asks, never which instance or which
//! version. Whatever goes wrong, the admin still learns what runs here and why nothing
//! more is known.
//!
//! There is no way to install an update from here, on purpose. A container that can
//! replace itself has to control Docker, which is root on the host, and this program
//! opens files strangers send.

use std::{
    sync::Once,
    time::{Duration, Instant},
};

use reqwest::{
    Client, Response, StatusCode,
    header::{ACCEPT, USER_AGENT},
    redirect::Policy,
};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::Mutex;
use veyvox_domain::ids::UserId;

use crate::{App, Result, clock};

const PATIENCE: Duration = Duration::from_secs(5);
/// How long an answer is good for.
const KEPT: Duration = Duration::from_hours(6);
/// How long none is. Long enough to leave a server alone that said "too often", short
/// enough to notice that the network is back.
const FAILURE_KEPT: Duration = Duration::from_mins(36);
/// Far more than a release is.
const MAX_ANSWER: usize = 512 * 1024;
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
}

/// How the instance was installed, which decides how it is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// From an image somebody else built.
    Prebuilt,
    /// From its source.
    Source,
    /// Nobody wrote it down.
    Unknown,
}

/// A release somebody can update to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    /// Its version.
    pub version: String,
    /// The page about it.
    pub url: String,
    /// When it was published, as GitHub writes it, or nothing.
    pub published_at: String,
}

/// Why the newest release is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Unknown {
    /// The operator does not want to ask.
    Disabled,
    /// There was no answer.
    Unreachable,
    /// GitHub was asked too often from here.
    RateLimited,
    /// The answer is not a release.
    Unparseable,
}

/// How what runs compares to the newest release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateState {
    /// It is the newest, or newer.
    UpToDate,
    /// There is a newer one.
    UpdateAvailable,
    /// Nobody can say.
    Unknown,
}

/// `GET /admin/instance/update-status`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct UpdateStatus {
    pub current: Build,
    pub latest: Option<Release>,
    pub state: UpdateState,
    /// When GitHub was asked, if it was.
    pub checked_at: Option<i64>,
    pub check_enabled: bool,
    /// Why `latest` is empty.
    pub reason: Option<Unknown>,
    pub channel: Channel,
}

/// What runs here.
#[derive(Debug, Clone, Serialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Build {
    pub version: String,
    pub commit: Option<String>,
}

/// What GitHub said last. Held while it is asked, so that everybody who wants to know
/// meanwhile gets that answer.
#[derive(Default)]
pub(crate) struct Updates(Mutex<Option<Finding>>);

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

        let settings = &self.settings.release;
        let finding = if settings.check {
            Some(self.updates.find(&settings.newest, again).await)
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
        })
    }
}

impl Updates {
    async fn find(&self, address: &str, again: bool) -> Finding {
        let wanted = Instant::now();
        let mut last = self.0.lock().await;

        // Somebody else may have asked while this one waited.
        if let Some(finding) = last
            .as_ref()
            .filter(|finding| finding.asked >= wanted || (!again && finding.is_good()))
        {
            return finding.clone();
        }

        // From when the answer is there, so that whoever waited for it takes it.
        let checked_at = clock::now();
        let release = ask(address).await;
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

async fn ask(address: &str) -> Result<Release, Unknown> {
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
        .and_then(|answer| read_release(&answer))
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
            return Err(Unknown::Unparseable);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// A release as GitHub describes it. One that is not finished is none.
fn read_release(answer: &Value) -> Option<Release> {
    if answer["draft"] == true || answer["prerelease"] == true {
        return None;
    }

    let tag = answer["tag_name"].as_str()?.trim();
    let version = tag.strip_prefix('v').unwrap_or(tag);
    parts(version)?;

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
    match (parts(current), parts(newest)) {
        (Some(current), Some(newest)) if current < newest => UpdateState::UpdateAvailable,
        (Some(_), Some(_)) => UpdateState::UpToDate,
        _ => UpdateState::Unknown,
    }
}

/// The three numbers a version begins with, and whether it is the release itself: what
/// has a name after them, as `1.5.0-beta-1`, comes before it.
fn parts(version: &str) -> Option<([u64; 3], bool)> {
    let mut parts = version.trim().splitn(3, '.');
    let (major, minor, rest) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = rest
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(rest.len());
    let (patch, name) = rest.split_at(digits);

    let number = |text: &str| {
        let is_number = text.bytes().all(|byte| byte.is_ascii_digit());
        is_number.then(|| text.parse().ok()).flatten()
    };
    let numbers = [number(major)?, number(minor)?, number(patch)?];
    Some((numbers, !name.starts_with('-')))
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
    #[case::a_prerelease(json!({ "tag_name": "v1.0.5", "prerelease": true }))]
    #[case::no_version(json!({ "tag_name": "nightly" }))]
    #[case::half_a_version(json!({ "tag_name": "v1.0" }))]
    #[case::no_tag(json!({}))]
    #[case::a_text(json!("v1.0.4"))]
    fn what_nobody_should_update_to_is_no_release(#[case] answer: Value) {
        assert_eq!(read_release(&answer), None);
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
