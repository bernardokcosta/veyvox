//! What roles and people may do, to look at and to change: in a role, and in what a
//! channel or category changes.

mod checklist;
mod editor;
mod entry;
mod follow;
mod groups;
mod lock_note;
mod overrides;
mod picker;
mod privacy;
mod role_bits;
mod staged;

pub(super) use self::{
    checklist::{Checklist, unheld_of},
    editor::OverridesEditor,
    follow::{Follow, Followed},
    groups::{CATEGORY, TEXT_CHANNEL, VOICE_CHANNEL, name as permission_name},
    lock_note::LockNote,
    overrides::{Overrides, use_overrides},
    privacy::Privacy,
    role_bits::{RoleBits, has_unheld},
};
