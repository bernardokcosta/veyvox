//! The browsers that want to be told. One belongs to the account it registered with
//! until the session it had then is over.

use serde_json::{Map, Value};
use url::Url;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_store::{
    Write,
    rusqlite::{Connection, OptionalExtension},
};

use super::{
    crypto::{BrowserKeys, ServerKeys, WrongKey},
    outbox::Subscription,
};
use crate::{App, Failure, Refusal, Result, accounts::tokens::Actor, clock};

/// How many browsers an account has. With one more, the one that registered first goes.
const MAX_FOR_ONE: i64 = 10;
/// The longest address of a browser at a service. Those in use are far shorter.
const ENDPOINT_MAX: usize = 2048;

/// A browser as it registers.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Registration {
    endpoint: String,
    p256dh: String,
    auth: String,
}

fn wrong(field: &str) -> Failure {
    Refusal::new(ErrorCode::ValidationFailed)
        .with("field", field)
        .into()
}

fn text(from: &Map<String, Value>, name: &str) -> Option<String> {
    from.get(name)?.as_str().map(str::to_owned)
}

impl App {
    /// The key a browser subscribes with, or none if nothing is pushed.
    ///
    /// # Errors
    ///
    /// Fails if the keys cannot be stored.
    pub async fn push_key(&self) -> Result<Option<String>> {
        if !self.settings.web_push {
            return Ok(None);
        }

        let stored = self.store.read(load_keys).await?;
        if let Some((public, _)) = stored {
            return Ok(Some(public));
        }

        let (public, private) = ServerKeys::generate();
        self.store
            .write(move |write| {
                // Somebody else may have asked at the same time.
                write.execute(
                    "UPDATE instance_settings SET push_vapid_public_key = ?1, push_vapid_private_key = ?2 \
                     WHERE push_vapid_private_key IS NULL OR push_vapid_public_key IS NULL",
                    (public, private),
                )?;
                Ok::<_, Failure>(load_keys(write)?.map(|(public, _)| public))
            })
            .await
    }

    /// Notifies this browser until the session it registers with is over. Whoever had
    /// it before is not notified there any more.
    ///
    /// # Errors
    ///
    /// Refuses with `push_disabled`, bots with `forbidden`, and with `validation_failed`,
    /// which names the field.
    pub async fn register_browser(&self, actor: &Actor, sent: &Value) -> Result<()> {
        self.push.registrations.take(actor.user_id)?;
        if !self.settings.web_push {
            return Err(ErrorCode::PushDisabled.into());
        }
        let Some(expires_at) = actor.expires_at.filter(|_| !actor.is_bot) else {
            return Err(ErrorCode::Forbidden.into());
        };
        let registration = self.read_registration(sent).await?;

        let user_id = actor.user_id;
        self.store
            .write(move |write| store_browser(write, user_id, &registration, expires_at))
            .await
    }

    async fn read_registration(&self, sent: &Value) -> Result<Registration> {
        let sent = sent.as_object().ok_or_else(|| wrong("body"))?;
        let endpoint = text(sent, "endpoint").ok_or_else(|| wrong("endpoint"))?;
        let address = self
            .service_at(&endpoint)
            .ok_or_else(|| wrong("endpoint"))?;
        let keys = sent
            .get("keys")
            .and_then(Value::as_object)
            .ok_or_else(|| wrong("keys"))?;
        let key = |name| text(keys, name).unwrap_or_default();
        let (p256dh, auth) = (key("p256dh"), key("auth"));
        BrowserKeys::read(&p256dh, &auth).map_err(|key| {
            wrong(match key {
                WrongKey::Public => "keys.p256dh",
                WrongKey::Auth => "keys.auth",
            })
        })?;

        // Last, because it asks others what the name means.
        if self.outbound.can_reach(&address).await {
            Ok(Registration {
                endpoint,
                p256dh,
                auth,
            })
        } else {
            Err(wrong("endpoint"))
        }
    }

    /// The address of a browser at its push service, if that is what it is.
    pub(super) fn service_at(&self, endpoint: &str) -> Option<Url> {
        let url = Url::parse(endpoint)
            .ok()
            .filter(|_| endpoint.len() <= ENDPOINT_MAX)?;
        // What is sent says who runs this instance and which browser is meant.
        let is_secret = url.scheme() == "https" || self.outbound.reaches_this_machine();
        is_secret.then_some(url)
    }

    /// Stops notifying a browser, if it is the account's.
    ///
    /// # Errors
    ///
    /// Refuses with `validation_failed` if no browser is named.
    pub async fn forget_browser(&self, user_id: UserId, sent: &Value) -> Result<()> {
        let endpoint = sent
            .as_object()
            .and_then(|sent| text(sent, "endpoint"))
            .ok_or_else(|| wrong("endpoint"))?;

        self.store
            .write(move |write| {
                write.execute(
                    "DELETE FROM push_subscriptions WHERE endpoint = ?1 AND user_id = ?2",
                    (endpoint, user_id),
                )?;
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Forgets a browser that its service does not know any more.
    pub(super) async fn drop_browser(&self, endpoint: String) -> Result<()> {
        self.push.outbox.resume(&endpoint);
        self.store
            .write(move |write| {
                write.execute(
                    "DELETE FROM push_subscriptions WHERE endpoint = ?1",
                    [endpoint],
                )?;
                Ok::<_, Failure>(())
            })
            .await
    }
}

fn store_browser(
    write: &Write<'_>,
    user_id: UserId,
    browser: &Registration,
    expires_at: i64,
) -> Result<()> {
    let now = clock::now();
    write.execute(
        "DELETE FROM push_subscriptions WHERE expires_at <= ?1",
        [now],
    )?;
    write.execute(
        "INSERT INTO push_subscriptions (endpoint, user_id, p256dh, auth, created_at, registered_at, expires_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6) \
         ON CONFLICT (endpoint) DO UPDATE SET user_id = excluded.user_id, p256dh = excluded.p256dh, \
           auth = excluded.auth, registered_at = excluded.registered_at, expires_at = excluded.expires_at",
        (
            &browser.endpoint,
            user_id,
            &browser.p256dh,
            &browser.auth,
            now,
            expires_at,
        ),
    )?;
    write.execute(
        "DELETE FROM push_subscriptions WHERE user_id = ?1 AND endpoint <> ?2 AND endpoint NOT IN ( \
           SELECT endpoint FROM push_subscriptions WHERE user_id = ?1 AND endpoint <> ?2 \
           ORDER BY registered_at DESC, created_at DESC LIMIT ?3)",
        (user_id, &browser.endpoint, MAX_FOR_ONE - 1),
    )?;
    Ok(())
}

/// The keys of the server as they are stored, if a browser ever asked for them.
pub(super) fn load_keys(connection: &Connection) -> Result<Option<(String, String)>> {
    let keys = connection
        .prepare_cached(
            "SELECT push_vapid_public_key, push_vapid_private_key FROM instance_settings \
             WHERE push_vapid_public_key IS NOT NULL AND push_vapid_private_key IS NOT NULL",
        )?
        .query_row([], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    Ok(keys)
}

/// The browsers of these accounts whose sessions are not over.
pub(super) fn browsers_of(
    connection: &Connection,
    accounts: &[UserId],
) -> Result<Vec<Subscription>> {
    let mut statement = connection.prepare_cached(
        "SELECT endpoint, p256dh, auth FROM push_subscriptions WHERE user_id = ?1 AND expires_at > ?2",
    )?;
    let mut browsers = Vec::new();
    for user_id in accounts {
        let of_one = statement.query_map((user_id, clock::now()), |row| {
            Ok(Subscription {
                user_id: *user_id,
                endpoint: row.get(0)?,
                p256dh: row.get(1)?,
                auth: row.get(2)?,
            })
        })?;
        for browser in of_one {
            browsers.push(browser?);
        }
    }
    Ok(browsers)
}

/// Whether a browser still belongs to an account.
pub(super) fn holds(connection: &Connection, user_id: UserId, endpoint: &str) -> Result<bool> {
    let holds = connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM push_subscriptions WHERE endpoint = ?1 AND user_id = ?2 AND expires_at > ?3)",
        )?
        .query_row((endpoint, user_id, clock::now()), |row| row.get(0))?;
    Ok(holds)
}

/// Forgets every browser, for an instance that pushes nothing any more.
pub(crate) fn forget_everybody(connection: &Connection) -> Result<()> {
    connection.execute("DELETE FROM push_subscriptions", [])?;
    Ok(())
}
