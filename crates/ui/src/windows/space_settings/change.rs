use dioxus::prelude::*;
use veyvox_client::api::Answer;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::spaces::ChangeSpace;

use crate::account::use_api;

/// Changes a space, and says whether it did.
pub(super) fn use_change(space: SpaceId) -> Callback<(ChangeSpace, Callback<Answer<()>>)> {
    let api = use_api();
    use_callback(move |(change, done): (ChangeSpace, Callback<Answer<()>>)| {
        let Some(api) = api.peek().clone() else {
            return;
        };
        spawn(async move {
            done.call(api.change_space(space, &change).await.map(|_| ()));
        });
    })
}
