//! Where pictures do not go from process to process on the card.

use std::{convert::Infallible, sync::Arc};

use crate::{CardTexture, Layer, Picture, Place, Problem, Size, Spot};

/// Shows pictures on the card, which does not exist here.
pub(crate) struct CardShow(Infallible);

impl CardShow {
    pub(crate) fn new(_: Size) -> Result<Self, Problem> {
        Err(Problem::Failed)
    }

    pub(crate) fn name(&self) -> &str {
        match self.0 {}
    }

    pub(crate) fn show(&mut self, _: &Arc<dyn Picture>) -> Result<(), Problem> {
        match self.0 {}
    }
}

/// Shows a page on the card, which does not exist here.
pub(crate) struct CardSheet(Infallible);

impl CardSheet {
    pub(crate) fn new(_: Size, _: bool) -> Result<Self, Problem> {
        Err(Problem::Failed)
    }

    pub(crate) fn name(&self) -> Option<&str> {
        match self.0 {}
    }

    pub(crate) fn take(&mut self, _: Layer, _: CardTexture) -> Result<(), Problem> {
        match self.0 {}
    }

    pub(crate) fn place_popup(&mut self, _: Option<Spot>) {
        match self.0 {}
    }

    pub(crate) fn publish(&self) -> Result<(), Problem> {
        match self.0 {}
    }

    pub(crate) fn read(&mut self, _: &mut [u8]) -> Result<(), Problem> {
        match self.0 {}
    }
}

/// Looks at such pictures.
pub(crate) struct CardView(Infallible);

impl CardView {
    pub(crate) fn open(_: &Place) -> Result<Self, Problem> {
        Err(Problem::Failed)
    }

    pub(crate) fn take(&mut self) -> Result<Option<u32>, Problem> {
        match self.0 {}
    }
}
