use dioxus::prelude::*;

use crate::account::use_api;

/// What servers allow that do not say anything else.
const USUAL_MB: u64 = 5;

/// How large the picture of a new sticker can be, in mebibytes.
pub(crate) fn use_max_size() -> ReadSignal<u64> {
    let api = use_api();
    let mut most = use_signal(|| USUAL_MB);
    use_future(move || async move {
        let Some(api) = api.peek().clone() else {
            return;
        };
        // The server says no itself if this is not known.
        if let Ok(info) = api.instance_info().await
            && let Ok(size) = u64::try_from(info.max_sticker_size_mb)
        {
            most.set(size);
        }
    });
    most.into()
}
