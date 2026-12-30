//! Work that goes on after whoever began it left the screen.

use dioxus::{
    core::{Runtime, ScopeId, Task, current_scope_id},
    prelude::*,
};

/// The place on the page that some work belongs to. It goes on for as long as that is there,
/// and may use everything that is kept there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Keeper(ScopeId);

impl Keeper {
    /// The component that is being drawn.
    pub(crate) fn here() -> Self {
        Self(current_scope_id())
    }

    pub(crate) fn spawn(self, work: impl Future<Output = ()> + 'static) -> Task {
        Runtime::current().in_scope(self.0, || spawn(work))
    }
}
