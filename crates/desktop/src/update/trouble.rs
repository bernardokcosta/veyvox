//! Why there is no new version.

use std::io;

use veyvox_update::Forged;

/// Its text is shown to whoever asks for help, so it has no address and no path in it.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Trouble {
    #[error("the place with the releases cannot be reached: {0}")]
    Unreachable(reqwest::Error),
    #[error("the place with the releases answers with {0}")]
    Status(u16),
    /// The connection ended early, or the place sent another part than the one asked for.
    #[error("the answer ended too early")]
    CutOff,
    #[error("the answer is larger than it may be")]
    TooLarge,
    #[error(transparent)]
    Forged(#[from] Forged),
    /// It is not the file that the list is about.
    #[error("the package is not the one of the release")]
    Damaged,
    #[error("the package cannot be kept: {0}")]
    Disk(#[from] io::Error),
}

impl From<reqwest::Error> for Trouble {
    fn from(error: reqwest::Error) -> Self {
        Self::Unreachable(error.without_url())
    }
}

impl Trouble {
    /// Whether the same question can have a better answer in a moment.
    pub(super) fn may_pass(&self) -> bool {
        const TOO_SLOW: u16 = 408;
        const TOO_MANY: u16 = 429;
        match self {
            // One that went where it may not go does so again.
            Self::Unreachable(error) => !error.is_redirect(),
            Self::CutOff => true,
            Self::Status(status) => matches!(*status, TOO_SLOW | TOO_MANY | 500..),
            Self::TooLarge | Self::Forged(_) | Self::Damaged | Self::Disk(_) => false,
        }
    }

    /// Whether what is here already can be the beginning of the right file. On a full disk it
    /// only takes room.
    pub(super) const fn keeps_part(&self) -> bool {
        matches!(self, Self::Unreachable(_) | Self::CutOff | Self::Status(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_may_pass_is_tried_again() {
        assert!(Trouble::CutOff.may_pass());
        assert!(Trouble::Status(503).may_pass());
        assert!(Trouble::Status(429).may_pass());
        assert!(!Trouble::Status(404).may_pass());
        assert!(!Trouble::Damaged.may_pass());
        assert!(!Trouble::Forged(Forged::Signature).may_pass());
    }

    #[test]
    fn a_full_disk_gets_its_room_back() {
        let full = Trouble::from(io::Error::from(io::ErrorKind::StorageFull));
        assert!(!full.may_pass() && !full.keeps_part());
        assert!(Trouble::CutOff.keeps_part());
    }
}
