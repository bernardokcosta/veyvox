use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ErrorCode;

/// Values that go with an error, such as the limit that was passed.
pub type Details = BTreeMap<&'static str, Value>;

macro_rules! error_codes {
    ($($name:ident, $status:literal, $wire:literal, $text:literal;)+) => {
        /// Why something was refused.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub enum ErrorCode {
            $(
                #[doc = $text]
                #[serde(rename = $wire)]
                $name,
            )+
        }

        impl ErrorCode {
            /// Every code.
            pub const ALL: &[Self] = &[$(Self::$name),+];

            /// The HTTP status of an answer with this code.
            #[must_use]
            pub const fn status(self) -> u16 {
                match self { $(Self::$name => $status),+ }
            }

            /// Its name on the wire.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$name => $wire),+ }
            }

            /// What it says, with the names of its details in `{{braces}}`.
            #[must_use]
            pub const fn text(self) -> &'static str {
                match self { $(Self::$name => $text),+ }
            }
        }
    };
}

/// The body of every answer that is not a success.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    /// What happened, in English. For people who read logs and write bots.
    pub error: String,
    /// The HTTP status.
    pub status_code: u16,
    /// What happened, for programs.
    pub code: ErrorCode,
    /// Values that go with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional, type = "ErrorDetails"))]
    pub details: Option<BTreeMap<String, Value>>,
    /// Seconds until it is worth trying again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub retry_after: Option<u64>,
    /// What there was too much of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub rate_limit_scope: Option<RateLimitScope>,
}

/// What a limit is about, so that a client knows what else has to wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum RateLimitScope {
    /// Everything from one address.
    Transport,
    /// Everything one account asks.
    Http,
    /// One kind of action, such as sending messages.
    Action,
}

impl ErrorBody {
    /// The answer for `code`.
    #[must_use]
    pub fn new(code: ErrorCode, details: Option<&Details>) -> Self {
        Self {
            error: describe(code, details),
            status_code: code.status(),
            code,
            details: details.map(|details| {
                details
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), value.clone()))
                    .collect()
            }),
            retry_after: None,
            rate_limit_scope: None,
        }
    }
}

/// The text of `code` with its details filled in.
fn describe(code: ErrorCode, details: Option<&Details>) -> String {
    details
        .into_iter()
        .flatten()
        .fold(code.text().to_owned(), |text, (name, value)| {
            let value = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            text.replace(&format!("{{{{{name}}}}}"), &value)
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_body_carries_the_status_and_name_of_its_code() {
        let body = serde_json::to_value(ErrorBody::new(ErrorCode::SpaceNotFound, None)).unwrap();

        assert_eq!(
            (&body["statusCode"], &body["code"]),
            (&json!(404), &json!("space_not_found"))
        );
        assert!(body.get("details").is_none());
    }

    #[test]
    fn details_are_filled_into_the_text() {
        let details = Details::from([("max", json!(5))]);

        let body = ErrorBody::new(ErrorCode::SoundboardFull, Some(&details));

        assert_eq!(body.error, "This soundboard can hold at most 5 sounds.");
        assert_eq!(body.details.unwrap()["max"], 5);
    }

    #[test]
    fn every_code_is_written_with_its_own_name() {
        for code in ErrorCode::ALL {
            assert_eq!(serde_json::to_value(code).unwrap(), code.as_str());
            assert!((400..600).contains(&code.status()), "{code:?}");
        }
    }
}
