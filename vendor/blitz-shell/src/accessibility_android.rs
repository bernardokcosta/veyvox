//! Veyvox: the app has a view of its own on Android. Whoever reads the page aloud asks it.

use crate::event::BlitzShellProxy;
use blitz_dom::BaseDocument;
use winit::{event::WindowEvent, window::Window};

/// The tree is only made when somebody asks for it.
pub struct AccessibilityState;

impl AccessibilityState {
    pub fn new(_window: &dyn Window, _proxy: BlitzShellProxy) -> Self {
        Self
    }

    pub fn update_tree(&mut self, _doc: &BaseDocument) {}

    pub fn process_window_event(&mut self, _window: &dyn Window, _event: &WindowEvent) {}
}
