//! Sends what waits in the outbox.

use std::time::Duration;

use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use reqwest::header::{
    AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue,
};
use sha2::{Digest as _, Sha256};
use tokio::time::timeout;
use url::Url;

use super::{
    crypto::{BrowserKeys, ServerKeys},
    outbox::{Job, Notification},
    subscriptions::{holds, load_keys},
};
use crate::{App, Failure, Result, clock};

/// Statuses with which a service says that there is no such browser.
const GONE: [u16; 2] = [404, 410];
const PATIENCE: Duration = Duration::from_secs(8);

const TTL: HeaderName = HeaderName::from_static("ttl");
const URGENCY: HeaderName = HeaderName::from_static("urgency");
const TOPIC: HeaderName = HeaderName::from_static("topic");

impl App {
    /// Starts sending as much as may be on its way at once.
    pub(super) fn send_waiting(&self) {
        while let Some(job) = self.push.outbox.take() {
            self.runtime.spawn(self.clone().send_from(job));
        }
    }

    /// Sends one, and then whatever waited for it.
    async fn send_from(self, first: Job) {
        let mut next = Some(first);
        while let Some(job) = next {
            if let Err(failure) = self.send(&job).await {
                tracing::error!(%failure, "a notification cannot be sent");
            }
            self.push.outbox.done(job.to.user_id);
            next = self.push.outbox.take();
        }
    }

    async fn send(&self, job: &Job) -> Result<()> {
        // The browser may have gone or changed hands while this waited.
        let (user_id, endpoint) = (job.to.user_id, job.to.endpoint.clone());
        let is_theirs = self
            .store
            .read(move |connection| holds(connection, user_id, &endpoint))
            .await?;
        if !is_theirs || job.is_stale() {
            return Ok(());
        }

        self.load_server_keys().await?;
        let Some(address) = self.service_at(&job.to.endpoint) else {
            return self.drop_browser(job.to.endpoint.clone()).await;
        };
        let app = self.clone();
        let sealed = {
            let (job, address) = (job.clone(), address.clone());
            // A moment of computing, which must not keep others waiting.
            self.runtime
                .spawn_blocking(move || app.seal(&job, &address))
                .await
                .map_err(|error| Failure::Broken(error.to_string()))??
        };
        // Everything else is ours and all right, so it is the key of the browser.
        let Some((headers, body)) = sealed else {
            return self.drop_browser(job.to.endpoint.clone()).await;
        };

        let outbox = &self.push.outbox;
        let answer = timeout(PATIENCE, self.outbound.post(address, headers, body)).await;
        match answer {
            Ok(Ok(status)) if GONE.contains(&status) => {
                return self.drop_browser(job.to.endpoint.clone()).await;
            }
            Ok(Ok(200..300)) => outbox.resume(&job.to.endpoint),
            // Neither the address nor who it is: they are private.
            Ok(Ok(status)) => {
                tracing::warn!(status, "a push service refused a notification");
                outbox.pause(&job.to.endpoint);
            }
            Ok(Err(error)) => {
                tracing::debug!(%error, "a push service cannot be reached");
                outbox.pause(&job.to.endpoint);
            }
            Err(_) => outbox.pause(&job.to.endpoint),
        }
        Ok(())
    }

    /// Makes sure that the keys of the server are at hand.
    async fn load_server_keys(&self) -> Result<()> {
        if self.push.keys.get().is_some() {
            return Ok(());
        }
        // Makes them if no browser ever asked for them.
        self.push_key().await?;
        let stored = self.store.read(load_keys).await?;
        let keys = stored
            .and_then(|(public, private)| ServerKeys::read(&public, &private))
            .ok_or_else(|| Failure::Broken("the keys for Web Push are no pair".to_owned()))?;
        self.push.keys.get_or_init(|| keys);
        Ok(())
    }

    /// The request, or `None` if it cannot be encrypted for this browser.
    fn seal(&self, job: &Job, address: &Url) -> Result<Option<(HeaderMap, Vec<u8>)>> {
        let sealed = BrowserKeys::read(&job.to.p256dh, &job.to.auth)
            .ok()
            .and_then(|browser| browser.seal(job.notification.json.as_bytes()));
        let Some(body) = sealed else {
            return Ok(None);
        };

        let keys =
            self.push.keys.get().ok_or_else(|| {
                Failure::Broken("the keys for Web Push are not loaded".to_owned())
            })?;
        let authorization = keys.authorization(
            &address.origin().ascii_serialization(),
            &contact(&self.settings.public_origin),
            clock::now() / 1000,
        );
        let headers = headers_for(&job.notification, &job.to.endpoint, &authorization)
            .map_err(|error| Failure::Broken(error.to_string()))?;
        Ok(Some((headers, body)))
    }
}

fn headers_for(
    notification: &Notification,
    endpoint: &str,
    authorization: &str,
) -> std::result::Result<HeaderMap, reqwest::header::InvalidHeaderValue> {
    let delivery = notification.delivery;
    let urgency = if delivery.is_urgent { "high" } else { "normal" };

    let mut headers = HeaderMap::new();
    headers.insert(AUTHORIZATION, HeaderValue::from_str(authorization)?);
    headers.insert(CONTENT_ENCODING, HeaderValue::from_static("aes128gcm"));
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(TTL, delivery.lifetime.as_secs().into());
    headers.insert(URGENCY, HeaderValue::from_static(urgency));
    if delivery.replaces {
        let topic = topic(endpoint, &notification.tag);
        headers.insert(TOPIC, HeaderValue::from_str(&topic)?);
    }
    Ok(headers)
}

/// The same for the same thing at one browser, and nothing that a service could
/// compare between two people.
fn topic(endpoint: &str, tag: &str) -> String {
    const LENGTH: usize = 32;
    let hash = Sha256::digest(format!("{endpoint}\n{tag}"));
    let mut topic = BASE64_URL_SAFE_NO_PAD.encode(hash);
    topic.truncate(LENGTH);
    topic
}

/// How a push service reaches whoever runs this instance.
fn contact(origin: &str) -> String {
    match Url::parse(origin) {
        Ok(url) if url.scheme() == "https" => url.origin().ascii_serialization(),
        Ok(url) => format!("mailto:push@{}", url.host_str().unwrap_or("localhost")),
        Err(_) => "mailto:push@localhost".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_learns_where_the_instance_is() {
        assert_eq!(
            contact("https://chat.example.com"),
            "https://chat.example.com"
        );
        assert_eq!(contact("http://localhost:3000"), "mailto:push@localhost");
    }

    #[test]
    fn a_topic_is_the_same_for_one_browser_and_another_for_the_next() {
        let one = topic("https://push.example.com/1", "msg:1");

        assert_eq!(one.len(), 32);
        assert_eq!(one, topic("https://push.example.com/1", "msg:1"));
        assert_ne!(one, topic("https://push.example.com/2", "msg:1"));
        assert_ne!(one, topic("https://push.example.com/1", "msg:2"));
    }
}
