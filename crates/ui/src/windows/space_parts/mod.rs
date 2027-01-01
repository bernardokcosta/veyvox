//! What the windows about spaces have in common.

mod card;
mod choose;
mod color;
mod field;
mod form;
mod given;
mod look;
mod notes;
mod pane;
mod picture;
mod role_draft;
mod transfer;

pub(super) use self::{
    card::{BannerStrip, ColorStrip, IconField, SpaceCard},
    choose::{Choosable, Tiles, Ways},
    color::{ColorField, is_color},
    field::{Area, Field, length},
    form::{BackButton, SavePill},
    given::{Choice, Given, given_roles, had, lock_reason, lock_reasons},
    look::{COLORS, Colors},
    notes::{Failed, FieldLabel, PageTitle, Rich, SmallTitle},
    pane::Pane,
    picture::{Cut, use_chooser},
    role_draft::Draft,
    transfer::{Heir, Heirs, use_transfer},
};

/// The way back, in the thin lines of `Drawn`.
pub(super) const BACK: &str = "M15 19l-7-7 7-7";

/// The colour of a role without one.
pub(super) const NO_COLOR: &str = "#b9bbbe";

pub(super) const REMOVE: &str =
    "M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z";
