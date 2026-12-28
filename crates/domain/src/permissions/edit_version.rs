//! Versions of permission values, so two editors do not overwrite each other.
//!
//! An editor sends the version of the value it loaded, and the server refuses
//! the write when the stored value has another one by then. A version is derived
//! from the value, and the clients derive the same one: changing how is a change
//! of the API.

use super::{OverrideRow, OverrideRule, Permissions, ScopeOverrides};

/// The version of an override that does not exist.
const NO_OVERRIDE: &str = "none";

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// The version of a role's permissions.
#[must_use]
pub fn role_version(permissions: Permissions) -> String {
    fingerprint(&format!("role:{permissions}"))
}

/// The version of one override, or of its absence.
#[must_use]
pub fn override_version(rule: Option<OverrideRule>) -> String {
    rule.map_or_else(
        || NO_OVERRIDE.to_owned(),
        |OverrideRule { allow, deny }| fingerprint(&format!("override:{allow}:{deny}")),
    )
}

/// The version of all overrides of a channel, whatever order they were listed in.
#[must_use]
pub fn override_set_version(overrides: &ScopeOverrides) -> String {
    let mut lines: Vec<_> = overrides
        .effective()
        .map(|OverrideRow { target, rule }| format!("{target}={}/{}", rule.allow, rule.deny))
        .collect();
    // Whole lines, as the clients do: "role:1=" comes after "role:10=".
    lines.sort_unstable();

    fingerprint(&format!("overrides:{}", lines.join(";")))
}

/// FNV-1a with 64 bits, in hexadecimal.
fn fingerprint(text: &str) -> String {
    let hash = text.bytes().fold(FNV_OFFSET, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
    });

    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_version_tells_a_missing_override_from_an_empty_one() {
        assert_ne!(
            override_version(None),
            override_version(Some(OverrideRule::default()))
        );
    }

    #[test]
    fn fingerprint_matches_the_published_vector() {
        // From the reference test suite of FNV.
        assert_eq!(fingerprint("foobar"), "85944171f73967e8");
    }
}
