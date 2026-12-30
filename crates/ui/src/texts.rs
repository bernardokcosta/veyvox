//! The words on the screen.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use veyvox_client::api::{Failure, Refusal};
use veyvox_locale::{Catalog, DateStyle, Language, Piece, Value};
use veyvox_protocol::{ErrorCode, Refused};

/// The texts in the language of the reader. Whoever reads one is drawn again when the
/// language changes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Texts(pub(crate) Signal<Catalog>);

impl Texts {
    pub(crate) fn language(self) -> Language {
        self.0.read().language()
    }

    pub(crate) fn get(self, key: &str) -> String {
        self.0.read().get(key).to_owned()
    }

    pub(crate) fn fill(self, key: &str, values: &[Value<'_>]) -> String {
        self.0.read().fill(key, values)
    }

    pub(crate) fn count(self, key: &str, count: u64) -> String {
        self.0.read().count(key, count, &[])
    }

    /// With other values than the number.
    pub(crate) fn count_with(self, key: &str, count: u64, values: &[Value<'_>]) -> String {
        self.0.read().count(key, count, values)
    }

    pub(crate) fn pieces(self, key: &str, values: &[Value<'_>]) -> Vec<Piece> {
        self.0.read().pieces(key, values)
    }

    pub(crate) fn number(self, value: u64) -> String {
        self.0.read().formats().number(value)
    }

    /// With one decimal, if it is not whole: "12.5".
    pub(crate) fn tenths(self, value: f64) -> String {
        self.0.read().formats().tenths(value)
    }

    /// With up to two decimals: "12.25".
    pub(crate) fn hundredths(self, value: f64) -> String {
        self.0.read().formats().hundredths(value)
    }

    /// Of seconds: "02:05".
    #[expect(clippy::unused_self, reason = "it belongs to the others")]
    pub(crate) fn duration(self, seconds: f64) -> String {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is a time and not negative"
        )]
        veyvox_locale::Formats::duration(seconds.max(0.0) as u64)
    }

    /// From 0 to 100: "50 %".
    pub(crate) fn percent(self, percent: u64) -> String {
        self.0.read().formats().percent(percent)
    }

    /// "20 ms"
    pub(crate) fn milliseconds(self, value: u64) -> String {
        self.0.read().formats().milliseconds(value)
    }

    /// "800 kbps", and from 1000 on "1.5 Mbps".
    pub(crate) fn speed(self, kbps: f64) -> String {
        const MEGA: f64 = 1000.0;
        let (key, value) = if kbps.round() < MEGA {
            ("common:units.kbps", self.tenths(kbps.round()))
        } else {
            ("common:units.mbps", self.tenths(kbps / MEGA))
        };
        self.fill(key, &[("value", &value)])
    }

    pub(crate) fn bytes(self, value: u64) -> String {
        self.0.read().formats().bytes(value)
    }

    /// Several things in a sentence: "a, b and c".
    pub(crate) fn list(self, items: &[String]) -> String {
        self.0.read().formats().list(items)
    }

    pub(crate) fn date(self, at_ms: i64, style: DateStyle) -> String {
        self.0.read().formats().date(at_ms, style)
    }

    /// How long ago something was: "5 minutes ago".
    pub(crate) fn ago(self, at_ms: i64, now_ms: i64) -> String {
        self.0.read().formats().relative_time(at_ms, now_ms)
    }

    /// Whether two points in time are on the same day for the reader.
    pub(crate) fn is_same_day(self, one_ms: i64, other_ms: i64) -> bool {
        self.0.read().formats().days_until(one_ms, other_ms) == 0
    }

    /// When a message was sent: the time today and yesterday, and the date before.
    pub(crate) fn when(self, at_ms: i64, now_ms: i64) -> String {
        let time = self.date(at_ms, DateStyle::Time);
        match self.0.read().formats().days_until(at_ms, now_ms) {
            0 => self.fill("common:time.today", &[("time", &time)]),
            -1 => self.fill("common:time.yesterday", &[("time", &time)]),
            _ => self.date(at_ms, DateStyle::DateTime),
        }
    }

    /// Why something did not work.
    pub(crate) fn failure(self, failure: &Failure) -> String {
        match failure {
            Failure::Refused(refusal) => self.refusal(refusal),
            Failure::Unreachable => self.get("native:server.errorUnreachable"),
            Failure::Unreadable => self.get("errors:generic"),
        }
    }

    fn refusal(self, refusal: &Refusal) -> String {
        match refusal.code {
            Some(code) => self.code(code, &refusal.details),
            None => self.get("errors:generic"),
        }
    }

    /// Why the server did not do something it was told over the connection.
    pub(crate) fn refused(self, refused: &Refused) -> String {
        self.code(
            refused.code,
            refused.details.as_ref().unwrap_or(&BTreeMap::new()),
        )
    }

    fn code(self, code: ErrorCode, details: &BTreeMap<String, serde_json::Value>) -> String {
        let details: Vec<(&str, String)> = details
            .iter()
            .map(|(name, value)| {
                let text = value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned);
                (name.as_str(), text)
            })
            .collect();
        let values: Vec<Value<'_>> = details
            .iter()
            .map(|(name, text)| (*name, text as &dyn std::fmt::Display))
            .collect();
        self.fill(&format!("errors:{}", code.as_str()), &values)
    }
}

/// The texts.
pub(crate) fn use_texts() -> Texts {
    use_context()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_the_server_refuses_with_has_a_text() {
        let english = Catalog::load(Language::En);
        for code in ErrorCode::ALL {
            let key = format!("errors:{}", code.as_str());
            assert!(english.has(&key), "{key}");
        }
    }
}
