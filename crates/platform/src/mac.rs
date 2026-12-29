//! What only a Mac has: a menu at the top of the screen, and an app that goes on without
//! its window, which the system tells what to open.

mod app;
mod menu;

pub use self::{
    app::{Delegate, News, was_started_by_login},
    menu::{AppMenu, Line, Section, SystemLine},
};
