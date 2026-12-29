//! Getting into a space with a code. Some let one in, others are asked.

use veyvox_client::api::{Answer, Api, Failure};
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::ErrorCode;

/// How long the words with a request can be.
pub(super) const MESSAGE_MOST: usize = 500;

/// What became of a code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    /// One is in the space.
    Entered(SpaceId),
    /// Its managers have to be asked.
    MustAsk(SpaceId),
    /// They were asked before.
    Waiting,
}

/// What became of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asked {
    Sent,
    /// There was one already.
    Waiting,
}

/// Uses a code.
pub(super) async fn enter(api: &Api, code: &str) -> Answer<Entry> {
    let failure = match api.join_space(code).await {
        Ok(space) => return Ok(Entry::Entered(space.id)),
        Err(failure) => failure,
    };
    match failure.code() {
        Some(ErrorCode::JoinRequestPending) => Ok(Entry::Waiting),
        Some(ErrorCode::JoinRequestRequired) => {
            if let Some(id) = space_in(&failure) {
                return Ok(Entry::MustAsk(id));
            }
            // It says what is wrong better than an answer without a space.
            let preview = api.invite_preview(code).await;
            preview.map_or(Err(failure), |space| Ok(Entry::MustAsk(space.space_id)))
        }
        _ => Err(failure),
    }
}

/// The space that a refusal is about.
fn space_in(failure: &Failure) -> Option<SpaceId> {
    let Failure::Refused(refusal) = failure else {
        return None;
    };
    refusal.details.get("spaceId")?.as_str()?.parse().ok()
}

/// Asks to be let in. `Ok(None)` if the space does not want to be asked any more: the code
/// is enough then.
pub(super) async fn ask(api: &Api, id: SpaceId, message: &str) -> Answer<Option<Asked>> {
    let message = Some(message.trim()).filter(|message| !message.is_empty());
    match api.ask_to_join(id, message.map(ToOwned::to_owned)).await {
        Ok(_) => Ok(Some(Asked::Sent)),
        Err(failure) => match failure.code() {
            Some(ErrorCode::JoinRequestPending) => Ok(Some(Asked::Waiting)),
            Some(ErrorCode::SpaceNotRequestable) => Ok(None),
            _ => Err(failure),
        },
    }
}
