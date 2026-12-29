use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;

use crate::{
    account::use_api,
    desk::use_desk,
    parts::use_toasts,
    place::{Place, use_place},
    texts::use_texts,
};

/// Opens a space that this account made or entered a moment ago. What is in it is not known
/// yet. Goes on when the window is closed that asked for it.
pub(super) fn use_enter() -> Callback<SpaceId> {
    let api = use_api();
    let desk = use_desk();
    let toasts = use_toasts();
    let texts = use_texts();
    let mut place = use_place();
    use_callback(move |id: SpaceId| {
        let is_known = desk
            .known
            .peek()
            .as_ref()
            .is_some_and(|world| world.space(id).is_some());
        if is_known {
            place.set(Place::Space(id, None));
            return;
        }
        let Some(api) = api.peek().clone() else {
            return;
        };
        desk.spawn(async move {
            match api.space(id).await {
                Ok(space) => {
                    desk.change(|world| world.space_joined(space));
                    place.set(Place::Space(id, None));
                }
                Err(failure) => toasts.warn(texts.failure(&failure)),
            }
        });
    })
}
