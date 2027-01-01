//! What the windows about spaces have in common.

mod card;
mod color;
mod field;
mod form;
mod given;
mod look;
mod name_editor;
mod notes;
mod pane;
mod picture;
mod role_draft;
mod transfer;

pub(super) use self::{
    card::{BannerStrip, ColorStrip, IconField, SpaceCard},
    color::{ColorField, is_color},
    field::{Area, Field, length},
    form::{Actions, BackButton, ChoiceRow, SavePill},
    given::{Choice, Given, given_roles, had, lock_reason, lock_reasons},
    look::{COLORS, Colors},
    name_editor::{NameEditor, Reply},
    notes::{Failed, FieldLabel, Label, PageTitle, Rich, SmallTitle},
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
pub(super) const RENAME: &str = "M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04a1 1 0 000-1.41l-2.34-2.34a1 1 0 00-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z";
/// A plus with heavier lines than the one of the channel list.
pub(super) const PLUS: &str = "M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z";

/// A small one that saves a part of a window.
pub(super) const SAVE: &str = "flex-shrink-0 px-2.5 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded transition-colors disabled:opacity-50 touch:min-h-10";
/// A wide one for what cannot be undone.
pub(super) const DELETE: &str = "w-full px-3 py-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-accent-rose text-sm font-medium hover:bg-accent-rose/20 transition-colors touch:min-h-10";
