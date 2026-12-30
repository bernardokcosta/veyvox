use serde::{Deserialize, Serialize};

/// The version of the terms of Veyvox itself, whose texts are in `crates/locale`.
///
/// It grows when something important in them changes. Everybody is asked again then.
pub const VEYVOX_TERMS: u32 = 1;

/// Which terms somebody accepted, or which there are to accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Terms {
    /// The version of those of Veyvox, or 0 for none.
    pub veyvox: u32,
    /// The revision of those of the server, or 0 for none.
    pub server: u32,
}

impl Terms {
    /// Whether whoever accepted these has nothing left to accept in `needed`.
    ///
    /// A server that went back to a backup counts its revisions from there again, so a
    /// higher one says nothing.
    #[must_use]
    pub const fn cover(self, needed: Self) -> bool {
        self.veyvox >= needed.veyvox && (needed.server == 0 || self.server == needed.server)
    }
}

/// How far an account is with the terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TermsState {
    /// Which it accepted.
    pub accepted: Terms,
    /// The revision of the terms of the server, or 0 if it has none.
    pub server_revision: u32,
}

/// `GET /instance/terms`: what the server has besides the terms of Veyvox.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerTerms {
    /// Which ones these are, or 0 if there are none.
    pub revision: u32,
    /// How the server may be used.
    pub terms_of_use: Option<String>,
    /// What it does with what it knows about people.
    pub privacy_policy: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_are_covered_by_the_same_ones() {
        let needed = Terms {
            veyvox: 1,
            server: 3,
        };

        assert!(needed.cover(needed));
        assert!(needed.cover(Terms::default()));
        assert!(!Terms::default().cover(needed));
        assert!(
            !Terms {
                veyvox: 2,
                server: 2
            }
            .cover(needed)
        );
    }
}
