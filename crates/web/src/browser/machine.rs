//! Asking a browser which computer it runs on.

use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    Navigator,
    js_sys::{Array, Function, Promise, Reflect},
};

use super::done;
use crate::machine::{Browser, Hints};

pub(super) async fn read(navigator: &Navigator) -> Browser {
    Browser {
        agent: navigator.user_agent().unwrap_or_default(),
        fingers: navigator.max_touch_points(),
        // Only some browsers have them.
        hints: hints(navigator).await.unwrap_or_default(),
    }
}

async fn hints(navigator: &Navigator) -> Result<Hints, JsValue> {
    let data = Reflect::get(navigator, &"userAgentData".into())?;
    if !data.is_object() {
        return Ok(Hints::default());
    }
    let text = |value: &JsValue, name: &str| Reflect::get(value, &name.into()).ok()?.as_string();
    let is_mobile = Reflect::get(&data, &"mobile".into())?.is_truthy();
    let mut hints = Hints {
        platform: text(&data, "platform"),
        is_mobile,
        ..Hints::default()
    };
    let ask: Result<Function, _> = Reflect::get(&data, &"getHighEntropyValues".into())?.dyn_into();
    if let Ok(ask) = ask {
        let wanted = Array::of2(&"architecture".into(), &"bitness".into());
        let asked = ask.call1(&data, &wanted)?.dyn_into::<Promise>()?;
        // Somebody can forbid it.
        if let Ok(more) = done(asked).await {
            hints.architecture = text(&more, "architecture");
            hints.bitness = text(&more, "bitness");
        }
    }
    Ok(hints)
}
