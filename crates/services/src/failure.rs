use serde_json::Value;
use veyvox_domain::permissions::Permissions;
use veyvox_protocol::{Details, ErrorBody, ErrorCode, RateLimitScope};
use veyvox_store::{StoreError, rusqlite};

/// The result of whatever a service does.
pub type Result<T, E = Failure> = std::result::Result<T, E>;

/// Why a service did not do what it was asked.
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    /// The request was not all right. Whoever asked is told why.
    #[error("refused: {}", .0.code.as_str())]
    Refused(Refusal),
    /// The server was not. Whoever asked learns only that; the log has the rest.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Something outside the database failed.
    #[error("{0}")]
    Broken(String),
}

/// A refusal and what goes with it.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    /// Why.
    pub code: ErrorCode,
    /// Values for the text, such as a limit.
    pub details: Details,
    /// Seconds until it is worth trying again.
    pub retry_after: Option<u64>,
    /// What there was too much of.
    pub scope: Option<RateLimitScope>,
}

impl Refusal {
    /// A refusal without details.
    #[must_use]
    pub const fn new(code: ErrorCode) -> Self {
        Self {
            code,
            details: Details::new(),
            retry_after: None,
            scope: None,
        }
    }

    /// Somebody lacks a permission. Of several, all are named.
    #[must_use]
    pub fn missing(needed: Permissions) -> Self {
        let names: Vec<_> = needed.iter_names().map(|(name, _)| name).collect();
        Self::new(ErrorCode::MissingPermission).with("permission", names.join(" or "))
    }

    /// Adds a value for the text.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<Value>) -> Self {
        self.details.insert(name, value.into());
        self
    }

    /// The same refusal, about something wider than one action.
    #[must_use]
    pub fn of(self, scope: RateLimitScope) -> Self {
        Self {
            scope: Some(scope),
            ..self
        }
    }

    /// Too much at once, and how many milliseconds to wait.
    #[must_use]
    pub fn too_fast(wait_ms: u64) -> Self {
        Self {
            retry_after: Some(wait_ms.div_ceil(1000).max(1)),
            scope: Some(RateLimitScope::Action),
            ..Self::new(ErrorCode::RateLimited)
        }
    }
}

impl From<Refusal> for ErrorBody {
    fn from(refusal: Refusal) -> Self {
        let details = (!refusal.details.is_empty()).then_some(&refusal.details);

        Self {
            retry_after: refusal.retry_after,
            rate_limit_scope: refusal.scope,
            ..Self::new(refusal.code, details)
        }
    }
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl From<ErrorCode> for Failure {
    fn from(code: ErrorCode) -> Self {
        Self::Refused(Refusal::new(code))
    }
}

impl From<rusqlite::Error> for Failure {
    fn from(error: rusqlite::Error) -> Self {
        Self::Store(error.into())
    }
}

impl From<Failure> for ErrorBody {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Refused(refusal) => refusal.into(),
            Failure::Store(_) | Failure::Broken(_) => {
                tracing::error!(error = %failure, "a request failed");
                Self::new(ErrorCode::InternalError, None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_says_why_and_a_breakdown_does_not() {
        let refused = ErrorBody::from(Failure::from(
            Refusal::new(ErrorCode::ContentTooLong).with("max", 4000),
        ));
        let broken = ErrorBody::from(Failure::Broken("the disk is full".to_owned()));

        assert_eq!(
            (refused.code, refused.status_code),
            (ErrorCode::ContentTooLong, 400)
        );
        assert_eq!(broken.code, ErrorCode::InternalError);
        assert!(!broken.error.contains("disk"));
    }

    #[test]
    fn a_wait_is_at_least_a_second() {
        assert_eq!(Refusal::too_fast(1).retry_after, Some(1));
        assert_eq!(Refusal::too_fast(1001).retry_after, Some(2));
    }
}
