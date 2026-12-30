//! Short sounds that belong to a space, for everybody in a voice channel. See
//! `docs/systems/soundboard.md`.

mod board;
mod button;
mod card;
mod clip;
mod icon;
mod kept;
mod library;
mod marks;
mod trim;
mod upload;
mod waveform;
mod window;

pub(crate) use self::{
    board::{is_about_sounds, use_board, use_board_provider},
    button::SoundboardButton,
    library::SoundLibrary,
    window::SoundboardWindow,
};
