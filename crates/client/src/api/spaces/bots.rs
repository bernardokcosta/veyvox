//! Finding the bots of others.

use veyvox_protocol::bots::{FoundBot, FoundBots};

use super::super::{Answer, Api, with};

impl Api {
    /// Bots with this in their name. Too few letters find nothing.
    ///
    /// # Errors
    ///
    /// See [`Failure`](super::super::Failure).
    pub async fn find_bots(&self, words: &str) -> Answer<Vec<FoundBot>> {
        let path = with("/bots/search", "q", words);
        Ok(self.get::<FoundBots>(&path).await?.bots)
    }
}
