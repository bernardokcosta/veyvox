//! Calls: the one this client is in, and everything that shows it.
//!
//! `veyvox-call` has the rules and the [`Engine`] carries what is said and shown. See
//! `docs/systems/voice.md`.

mod around;
mod away;
mod choices;
mod cues;
mod engine;
mod film;
mod floating;
mod incoming;
mod inspector;
mod keys;
mod lens;
mod look;
mod menu;
mod notices;
mod outside;
mod people;
mod phone;
mod plugged;
mod profile;
mod quality;
mod rights;
mod stage;
mod tiles;

pub(crate) use around::{Heard, is_for_the_absent};
pub(crate) use choices::{CLICK_DELAY, Choices, Layout, OwnView};
pub(crate) use cues::effect_volume;
pub use engine::{Engine, EngineCall, Fit};
pub(crate) use film::Film;
pub(crate) use floating::FloatingCall;
pub(crate) use incoming::IncomingCall;
pub(crate) use inspector::{ConnectionInfo, quality_color};
pub(crate) use keys::{CallKeys, use_call_keys, use_call_keys_provider, use_choosing_keys};
pub(crate) use lens::{is_mirrored, use_next_camera};
pub(crate) use look::{Look, use_look, use_look_of_call, use_look_provider};
pub(crate) use menu::{can_move, percent, use_person_menu};
pub(crate) use outside::{use_camera_pause, use_shown_call};
pub(crate) use people::{Participant, participants};
pub(crate) use phone::{Phone, use_call, use_inspection, use_phone, use_phone_provider};
pub(crate) use profile::SharedScreen;
pub(crate) use quality::{QualityControls, QualitySummary, ShareSettings};
pub(crate) use rights::use_rights;
pub(crate) use stage::{CallStage, PocketStage, use_people_of_call};
pub(crate) use tiles::RoomKey;
