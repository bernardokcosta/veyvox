//! What the clients show: every screen, drawn the same on a computer, in a browser and on
//! a phone.
//!
//! It knows no window, no disk and no operating system. What it needs from them, a
//! [`Host`] gives it. See `docs/systems/clients.md`.

mod account;
mod activity;
mod address;
mod adoption;
mod alerts;
mod app;
mod bar;
mod calls;
mod clock;
mod desk;
mod films;
mod frame;
mod games;
mod host;
mod keys;
mod layers;
mod layout;
mod measure;
mod outbox;
mod own;
mod pages;
mod parts;
mod people;
mod pick;
mod place;
mod pocket;
mod push;
mod recovery;
mod screens;
mod settings;
mod soundboard;
mod stickers;
mod system;
mod talk;
mod tasks;
mod terms;
mod text;
mod texts;
mod transfers;
mod troubles;
mod updates;
mod upgrade;
mod viewers;
mod watched;
mod windows;
mod wording;

pub use crate::{
    activity::{Binding, Detector, Program},
    adoption::{Adopted, CODES, Device, adopt, is_new},
    app::App,
    calls::{Engine, EngineCall, Fit},
    films::Films,
    host::{Area, Field, Host, Percent, Prepared, Shown, TextEdit, TextSpot, Wait, Wanted},
    keys::{KeyAction, Keybind},
    pages::{EngineState, Hold, Missing, Pages, PagesNews},
    recovery::{Facts, Recovery, Remedy, Rescuer, Trouble},
    settings::{Scale, Settings, Theme},
    system::{
        About, Allowed, Arch, Autostart, Call, GlobalKeys, Goal, Handed, KeyPress, Machine, Notice,
        Notices, OngoingCall, Os, Permit, Permits, Portal, Press, Push, PushWords, RELEASES,
        ScreenKeyboard, Tastes, TitleBar, UpdateState, UpdateWay, Which, WindowOrder, WindowShape,
        WindowState,
    },
};

/// The styles of everything in here. `pnpm style` writes them.
pub const STYLE: &str = include_str!("../assets/style.css");
