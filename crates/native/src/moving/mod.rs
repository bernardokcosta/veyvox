//! Moving pictures that another program makes, and this window shows: of calls, and of films.

mod gallery;
mod picture;

use std::{fmt::Debug, hash::Hash};

pub use self::{
    gallery::{Easel, Gallery},
    picture::Picture,
};

/// What the pictures are of.
pub trait Subject: Copy + Eq + Hash + Debug + Send + 'static {}

impl<T: Copy + Eq + Hash + Debug + Send + 'static> Subject for T {}
