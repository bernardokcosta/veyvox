//! Accounts: signing up and in, sessions, tokens of bots, and how an account
//! appears to others.

pub mod deletion;
pub mod invites;
pub mod mutuals;
mod names;
mod passwords;
mod profile;
pub mod security;
pub mod settings;
mod sign_in;
mod sign_up;
pub mod tokens;

pub use names::NameProblem;
pub(crate) use passwords::Passwords;
pub use profile::{PROFILE_COLUMNS, PROFILE_WIDTH, ProfileRow};
pub use sign_up::{InviteAnswer, NameAnswer};
pub(crate) use tokens::SessionTokens;

/// The shortest password somebody can choose.
pub const PASSWORD_MIN: usize = 8;

/// Colours an account can have instead of a picture.
pub const AVATAR_COLORS: &[&str] = &["mint", "sky", "lavender", "coral", "rose", "teal", "amber"];
