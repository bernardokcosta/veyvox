//! Who is writing.

use std::collections::HashMap;

use veyvox_domain::ids::{ConversationId, UserId};

/// Somebody who says nothing more for this long has stopped.
const LASTS_MS: i64 = 5000;

/// Somebody who is writing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typist {
    /// Who.
    pub user_id: UserId,
    /// Their username, in case nobody here knows them.
    pub username: String,
    /// Until when they are believed to write, in milliseconds since 1970.
    pub until_ms: i64,
}

/// Who is writing where.
#[derive(Debug, Clone, Default)]
pub(super) struct Typing(HashMap<ConversationId, Vec<Typist>>);

impl Typing {
    /// Everybody who wrote lately, whoever began first comes first.
    pub(super) fn of(&self, id: ConversationId) -> &[Typist] {
        self.0.get(&id).map_or(&[], Vec::as_slice)
    }

    pub(super) fn start(
        &mut self,
        id: ConversationId,
        user_id: UserId,
        username: String,
        now_ms: i64,
    ) {
        let until_ms = now_ms + LASTS_MS;
        let typists = self.0.entry(id).or_default();
        typists.retain(|it| it.until_ms > now_ms);
        match typists.iter_mut().find(|it| it.user_id == user_id) {
            Some(typist) => typist.until_ms = until_ms,
            None => typists.push(Typist {
                user_id,
                username,
                until_ms,
            }),
        }
    }

    pub(super) fn stop(&mut self, id: ConversationId, user_id: UserId) {
        if let Some(typists) = self.0.get_mut(&id) {
            typists.retain(|it| it.user_id != user_id);
        }
    }

    pub(super) fn forget(&mut self, id: ConversationId) {
        self.0.remove(&id);
    }
}
