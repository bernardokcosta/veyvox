//! What somebody told the system about how every app shall look.

/// Less of what not everybody bears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Looks {
    /// Things shall not move unless they have to.
    pub less_motion: bool,
    /// Nothing shall shine through what is over it.
    pub less_glass: bool,
}

impl Looks {
    /// Asks the system. What it does not know counts as not wanted. Needs a tokio runtime,
    /// and on macOS the main thread, but only to begin.
    pub fn read() -> impl Future<Output = Self> + Send + 'static {
        crate::system::looks::read()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn every_system_says_something() {
        // What it says is up to whoever uses the computer, but not whether it answers.
        let first = Looks::read().await;
        assert_eq!(first, Looks::read().await);
    }
}
