//! Who may do what in a space and its channels.
//!
//! The specification is `docs/systems/permissions.md`, and `tests/permissions_cases.rs` holds
//! them to its answers. The server decides by them, and the clients show what it decides.

mod bits;
mod edit_version;
mod held_bits;
mod hierarchy;
mod overrides;
mod resolution;

pub use bits::{InvalidPermissions, Permissions};
pub use edit_version::{override_set_version, override_version, role_version};
pub use held_bits::{HeldBitsRefusal, check_override_change, check_role_change};
pub use hierarchy::{Authority, HierarchyStanding, RolePosition, top_role_position};
pub use overrides::{ChannelOverrides, OverrideRow, OverrideRule, OverrideTarget, ScopeOverrides};
pub use resolution::{AssignedRole, Subject, resolve};
