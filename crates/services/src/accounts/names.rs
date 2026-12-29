//! What somebody is told about a name that cannot be signed up with.

use veyvox_domain::accounts::{NAME_MAX, NAME_MIN, NameProblem};
use veyvox_protocol::ErrorCode;

use crate::Refusal;

impl From<NameProblem> for Refusal {
    fn from(problem: NameProblem) -> Self {
        match problem {
            NameProblem::Length => Self::new(ErrorCode::UsernameLengthInvalid)
                .with("min", NAME_MIN)
                .with("max", NAME_MAX),
            NameProblem::Characters => Self::new(ErrorCode::UsernameCharactersInvalid),
        }
    }
}
