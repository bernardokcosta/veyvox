//! Nobody hands out, denies or takes back a permission they do not hold.
//!
//! The rules compare the value before and after an edit, so a bit somebody more
//! senior set stays where it is while the others change. They come after the
//! role hierarchy, which decides which roles may be edited at all.

use super::{OverrideRule, Permissions};

/// Why an edit is refused. Each has an error code of the API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HeldBitsRefusal {
    /// The edit would give a permission the editor lacks.
    #[error("cannot grant a permission you do not have")]
    Grant,
    /// The edit would deny a permission the editor lacks.
    #[error("cannot deny a permission you do not have")]
    Deny,
    /// The edit would undo what somebody else set for a permission the editor lacks.
    #[error("cannot change a permission you do not have")]
    Change,
}

impl HeldBitsRefusal {
    /// The error code clients translate.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Grant => "cannot_grant_unowned_permissions",
            Self::Deny => "cannot_deny_unowned_permissions",
            Self::Change => "cannot_change_unowned_permissions",
        }
    }
}

/// Checks an edit of a role's permissions by somebody who holds `held` in the space.
///
/// # Errors
///
/// Returns why the edit is refused.
pub fn check_role_change(
    held: Permissions,
    before: Permissions,
    after: Permissions,
) -> Result<(), HeldBitsRefusal> {
    refuse_if(
        has_unheld(held, after.difference(before)),
        HeldBitsRefusal::Grant,
    )?;
    refuse_if(
        has_unheld(held, before.difference(after)),
        HeldBitsRefusal::Change,
    )
}

/// Checks an edit of an override by somebody who holds `held` in the space.
///
/// An override that does not exist yet, or no longer will, is the default one.
///
/// # Errors
///
/// Returns why the edit is refused.
pub fn check_override_change(
    held: Permissions,
    before: OverrideRule,
    after: OverrideRule,
) -> Result<(), HeldBitsRefusal> {
    let cleared = before
        .allow
        .difference(after.allow)
        .union(before.deny.difference(after.deny));

    refuse_if(
        has_unheld(held, after.allow.difference(before.allow)),
        HeldBitsRefusal::Grant,
    )?;
    refuse_if(
        has_unheld(held, after.deny.difference(before.deny)),
        HeldBitsRefusal::Deny,
    )?;
    refuse_if(has_unheld(held, cleared), HeldBitsRefusal::Change)
}

/// Whether `switched` has a bit `held` lacks. Who holds every permission also
/// holds the bits no permission defines, so an old row never blocks them.
const fn has_unheld(held: Permissions, switched: Permissions) -> bool {
    !held.contains(Permissions::all()) && !held.contains(switched)
}

const fn refuse_if(condition: bool, refusal: HeldBitsRefusal) -> Result<(), HeldBitsRefusal> {
    if condition { Err(refusal) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_role_change_refuses_granting_an_unheld_bit() {
        let result = check_role_change(
            Permissions::SPEAK,
            Permissions::empty(),
            Permissions::STREAM,
        );

        assert_eq!(result, Err(HeldBitsRefusal::Grant));
    }

    #[test]
    fn check_role_change_leaves_an_unheld_bit_that_stays() {
        let before = Permissions::STREAM;

        assert_eq!(
            check_role_change(Permissions::SPEAK, before, before | Permissions::SPEAK),
            Ok(())
        );
    }

    #[test]
    fn check_role_change_lets_a_holder_of_everything_clear_an_undefined_bit() {
        let undefined = Permissions::from_bits_retain(1 << 40);

        assert_eq!(
            check_role_change(Permissions::all(), undefined, Permissions::empty()),
            Ok(())
        );
    }

    #[test]
    fn check_override_change_refuses_deleting_an_unheld_deny() {
        let before = OverrideRule {
            allow: Permissions::empty(),
            deny: Permissions::STREAM,
        };

        let result = check_override_change(Permissions::SPEAK, before, OverrideRule::default());

        assert_eq!(result, Err(HeldBitsRefusal::Change));
    }
}
