//! How far a mouse is moved, straight from it: without the acceleration of the system, and
//! without waiting for the thread of a window.
//!
//! Only Windows needs this. On other systems the window says it as well.

/// Why a mouse cannot be followed.
#[derive(Debug, thiserror::Error)]
pub enum MouseError {
    /// The window has to do it.
    #[error("this system tells only the window about the mouse")]
    OnlyWindow,
    /// The system refused.
    #[error("the system does not tell about the mouse: {0}")]
    Failed(String),
}

/// What gets the steps, to the right and down. It is called from another thread and must not
/// wait.
pub(crate) type Sink = Box<dyn Fn(f64, f64) + Send>;

/// Follows the mouse until this is dropped, whatever window is in front. Only one at a time
/// hears of it.
pub struct Motion {
    #[cfg(windows)]
    _reader: crate::system::mouse::Reader,
}

impl Motion {
    /// Begins to follow it. Several steps within half a millisecond are told as one.
    ///
    /// # Errors
    ///
    /// [`MouseError`] if only the window can.
    pub fn follow(tell: impl Fn(f64, f64) + Send + 'static) -> Result<Self, MouseError> {
        let tell: Sink = Box::new(tell);
        #[cfg(windows)]
        {
            crate::system::mouse::Reader::start(tell).map(|reader| Self { _reader: reader })
        }
        #[cfg(not(windows))]
        {
            drop(tell);
            Err(MouseError::OnlyWindow)
        }
    }
}
