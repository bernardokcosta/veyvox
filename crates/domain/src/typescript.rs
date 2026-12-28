//! What the types of this crate are in TypeScript.
//!
//! Ids and permissions have 64 bits, which a JavaScript number does not hold, so JSON
//! carries all of them as text.

use crate::{mentions::RoleMention, permissions::Permissions};

macro_rules! written_as_text {
    ($type:ty) => {
        impl ts_rs::TS for $type {
            type WithoutGenerics = Self;
            type OptionInnerType = Self;

            fn name(_: &ts_rs::Config) -> String {
                "string".to_owned()
            }

            fn inline(config: &ts_rs::Config) -> String {
                Self::name(config)
            }
        }
    };
}

pub(crate) use written_as_text;

written_as_text!(Permissions);
written_as_text!(RoleMention);
