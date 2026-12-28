//! What proves who somebody is: the session of a person, signed by this instance,
//! and the token of a bot, of which only a hash is stored.

use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_store::{StoreError, rusqlite::OptionalExtension};

use crate::{App, Failure, Result, clock};

const BOT_PREFIX: &str = "bsb_";
const BOT_ID_LENGTH: usize = 16;
const BOT_SECRET_LENGTH: usize = 43;
/// How often a token's last use is written down.
const LAST_USED_INTERVAL_MS: i64 = 60_000;

/// Somebody who proved who they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    /// Which account.
    pub user_id: UserId,
    /// Whether a program uses it.
    pub is_bot: bool,
    /// What a bot signed in with, of which only one can be connected at a time.
    pub bot_credential: Option<String>,
    /// When the session of a person ends, in milliseconds. A bot token does not end.
    pub expires_at: Option<i64>,
}

/// Signs and reads sessions: JSON Web Tokens with HMAC-SHA256.
pub(crate) struct SessionTokens {
    key: Hmac<Sha256>,
    lifetime_seconds: i64,
}

#[derive(Deserialize)]
struct Header<'a> {
    alg: &'a str,
}

/// What a session says. Times are seconds since 1970, with a fraction.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Claims {
    user_id: UserId,
    username: String,
    iat: f64,
    exp: f64,
}

impl SessionTokens {
    #[expect(clippy::expect_used, reason = "HMAC takes a key of any length")]
    pub(crate) fn new(secret: &str, lifetime_seconds: i64) -> Self {
        let key = Hmac::new_from_slice(secret.as_bytes()).expect("a key for HMAC");
        Self {
            key,
            lifetime_seconds,
        }
    }

    /// A session that starts at `issued_at`, in milliseconds.
    #[expect(clippy::cast_precision_loss, reason = "times are far below 2^53")]
    pub(crate) fn sign(&self, user_id: UserId, username: &str, issued_at: i64) -> Result<String> {
        let iat = issued_at as f64 / 1000.0;
        let claims = Claims {
            user_id,
            username: username.to_owned(),
            iat,
            exp: iat.floor() + self.lifetime_seconds as f64,
        };
        let claims =
            serde_json::to_vec(&claims).map_err(|error| Failure::Broken(error.to_string()))?;

        let signed = format!(
            "{}.{}",
            BASE64_URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#),
            BASE64_URL_SAFE_NO_PAD.encode(claims)
        );
        let signature = self
            .key
            .clone()
            .chain_update(&signed)
            .finalize()
            .into_bytes();
        Ok(format!(
            "{signed}.{}",
            BASE64_URL_SAFE_NO_PAD.encode(signature)
        ))
    }

    /// The claims, if this instance signed them and they are not over.
    fn read(&self, token: &str, now: i64) -> Option<Claims> {
        let (signed, signature) = token.rsplit_once('.')?;
        let signature = BASE64_URL_SAFE_NO_PAD.decode(signature).ok()?;
        self.key
            .clone()
            .chain_update(signed)
            .verify_slice(&signature)
            .ok()?;

        let (header, claims) = signed.split_once('.')?;
        let header = BASE64_URL_SAFE_NO_PAD.decode(header).ok()?;
        if serde_json::from_slice::<Header<'_>>(&header).ok()?.alg != "HS256" {
            return None;
        }

        let claims: Claims =
            serde_json::from_slice(&BASE64_URL_SAFE_NO_PAD.decode(claims).ok()?).ok()?;
        #[expect(clippy::cast_precision_loss, reason = "times are far below 2^53")]
        let now = now as f64 / 1000.0;
        (claims.iat > 0.0 && claims.exp > now).then_some(claims)
    }
}

/// The two parts of `bsb_<id>.<secret>`.
fn split_bot_token(token: &str) -> Option<(&str, &str)> {
    let (id, secret) = token.strip_prefix(BOT_PREFIX)?.split_once('.')?;
    let is_id = id.len() == BOT_ID_LENGTH
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    let is_secret = secret.len() == BOT_SECRET_LENGTH
        && secret
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    (is_id && is_secret).then_some((id, secret))
}

/// The hash of a secret, as it is stored: lowercase hexadecimal SHA-256.
#[must_use]
pub fn hash_secret(secret: &str) -> String {
    to_hex(&Sha256::digest(secret))
}

/// Whether `secret` is the one with this stored hash. Takes as long for any wrong one.
#[must_use]
pub fn is_secret(secret: &str, stored_hash: &str) -> bool {
    hash_secret(secret)
        .as_bytes()
        .ct_eq(stored_hash.as_bytes())
        .into()
}

/// Bytes in lowercase hexadecimal.
#[must_use]
pub fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 15])
        .filter_map(|digit| DIGITS.get(usize::from(digit)).copied().map(char::from))
        .collect()
}

/// A new secret for something other programs sign in with.
#[must_use]
pub fn new_secret() -> String {
    BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// A new token for a bot: its id, and the whole of it, which is shown once.
#[must_use]
pub fn new_bot_token() -> (String, String, String) {
    let id = to_hex(&rand::random::<[u8; 8]>());
    let secret = new_secret();
    let token = format!("{BOT_PREFIX}{id}.{secret}");
    (id, token, hash_secret(&secret))
}

impl App {
    /// Who is behind a session or a bot token.
    ///
    /// # Errors
    ///
    /// Refuses with `unauthorized`, or with `account_deleted`.
    pub async fn authenticate(&self, token: &str) -> Result<Actor> {
        if token.starts_with(BOT_PREFIX) {
            return self.authenticate_bot(token).await;
        }

        let claims = self
            .sessions
            .read(token, clock::now())
            .ok_or(ErrorCode::Unauthorized)?;
        let account = self
            .facts
            .account(claims.user_id)
            .filter(|account| !account.is_deleted)
            .ok_or(ErrorCode::AccountDeleted)?;

        #[expect(clippy::cast_precision_loss, reason = "times are far below 2^53")]
        let is_revoked = account
            .password_changed_at
            .is_some_and(|changed_at| claims.iat < changed_at as f64 / 1000.0);
        if is_revoked || account.has_bot_tokens {
            return Err(ErrorCode::Unauthorized.into());
        }

        #[expect(clippy::cast_possible_truncation, reason = "a time far below 2^53")]
        let expires_at = (claims.exp * 1000.0) as i64;
        Ok(Actor {
            user_id: claims.user_id,
            is_bot: account.is_bot,
            bot_credential: account
                .is_bot
                .then(|| format!("account:{}", claims.user_id)),
            expires_at: Some(expires_at),
        })
    }

    async fn authenticate_bot(&self, token: &str) -> Result<Actor> {
        let (id, secret) = split_bot_token(token).ok_or(ErrorCode::Unauthorized)?;
        let id = id.to_owned();

        let stored = self
            .store
            .read({
                let id = id.clone();
                move |connection| {
                    Ok::<_, StoreError>(
                        connection
                            .prepare_cached("SELECT bot_id, token_hash, last_used_at FROM bot_tokens WHERE id = ?1")?
                            .query_row([id], |row| {
                                Ok((row.get::<_, UserId>(0)?, row.get::<_, String>(1)?, row.get::<_, Option<i64>>(2)?))
                            })
                            .optional()?,
                    )
                }
            })
            .await?;
        let (user_id, _, last_used_at) = stored
            .filter(|(_, hash, _)| is_secret(secret, hash))
            .ok_or(ErrorCode::Unauthorized)?;

        let account = self
            .facts
            .account(user_id)
            .filter(|account| !account.is_deleted)
            .ok_or(ErrorCode::AccountDeleted)?;
        if !account.is_bot {
            return Err(ErrorCode::Unauthorized.into());
        }

        let now = clock::now();
        if last_used_at.is_none_or(|used_at| now - used_at >= LAST_USED_INTERVAL_MS) {
            let id = id.clone();
            self.store
                .write(move |write| {
                    write.execute(
                        "UPDATE bot_tokens SET last_used_at = ?2 WHERE id = ?1",
                        (id, now),
                    )?;
                    Ok::<_, StoreError>(())
                })
                .await?;
        }

        Ok(Actor {
            user_id,
            is_bot: true,
            bot_credential: Some(format!("token:{id}")),
            expires_at: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const ALICE: UserId = UserId::new(9_007_199_254_740_993);
    const NOW: i64 = 1_800_000_000_500;

    fn tokens() -> SessionTokens {
        SessionTokens::new(&"x".repeat(32), 60)
    }

    #[test]
    fn a_signed_session_is_read_until_it_is_over() {
        let token = tokens().sign(ALICE, "alice", NOW).unwrap();

        let claims = tokens().read(&token, NOW).unwrap();

        assert_eq!((claims.user_id, claims.username.as_str()), (ALICE, "alice"));
        assert!((claims.iat - 1_800_000_000.5).abs() < 0.001);
        assert!(tokens().read(&token, NOW + 60_000).is_none());
    }

    #[test]
    fn a_session_of_the_typescript_server_is_read() {
        // One part on each line, or scanners take it for a token of somebody.
        let token = include_str!("../../tests/fixtures/jsonwebtoken.txt")
            .lines()
            .collect::<Vec<_>>()
            .join(".");

        assert_eq!(tokens().read(&token, NOW).unwrap().user_id, ALICE);
    }

    #[test]
    fn a_session_signed_with_another_secret_or_changed_is_not_read() {
        let token = tokens().sign(ALICE, "alice", NOW).unwrap();
        let claims = BASE64_URL_SAFE_NO_PAD
            .encode(r#"{"userId":"1","username":"root","iat":1,"exp":9999999999}"#);
        let mut parts: Vec<_> = token.split('.').collect();
        parts[1] = &claims;

        assert!(
            SessionTokens::new(&"y".repeat(32), 60)
                .read(&token, NOW)
                .is_none()
        );
        assert!(tokens().read(&parts.join("."), NOW).is_none());
    }

    #[test]
    fn a_session_that_names_another_algorithm_is_not_read() {
        let tokens = tokens();
        let claims = r#"{"userId":"1","username":"root","iat":1,"exp":9999999999}"#;
        let signed = [r#"{"alg":"none"}"#, claims]
            .map(|part| BASE64_URL_SAFE_NO_PAD.encode(part))
            .join(".");
        let signature = tokens
            .key
            .clone()
            .chain_update(&signed)
            .finalize()
            .into_bytes();

        assert!(
            tokens
                .read(
                    &format!("{signed}.{}", BASE64_URL_SAFE_NO_PAD.encode(signature)),
                    NOW
                )
                .is_none()
        );
        assert!(tokens.read(&format!("{signed}."), NOW).is_none());
    }

    #[rstest]
    #[case::without_a_secret("bsb_0123456789abcdef.")]
    #[case::with_a_short_id("bsb_0123.AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")]
    #[case::with_other_characters(
        "bsb_0123456789abcdeg.AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    )]
    fn a_malformed_bot_token_has_no_parts(#[case] token: &str) {
        assert_eq!(split_bot_token(token), None);
    }

    #[test]
    fn a_new_bot_token_matches_its_own_hash_only() {
        let (id, token, hash) = new_bot_token();
        let (token_id, secret) = split_bot_token(&token).unwrap();

        assert_eq!(token_id, id);
        assert!(is_secret(secret, &hash));
        assert!(!is_secret(&new_secret(), &hash));
    }
}
