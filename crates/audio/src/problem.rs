/// Why a device cannot be used, or not any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    /// The system or the person does not allow it.
    #[error("it is not allowed")]
    Denied,
    /// It is not there, or not any more.
    #[error("it is not there")]
    Missing,
    /// Something else uses it alone.
    #[error("something else uses it")]
    Busy,
    /// This system cannot do it. Only for what the computer plays.
    #[error("this system cannot do it")]
    Unsupported,
    /// Anything else. The log says more.
    #[error("it failed")]
    Failed,
}
