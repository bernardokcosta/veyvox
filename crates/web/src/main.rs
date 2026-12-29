//! The clients as a page: [`veyvox_ui`], and what that needs from a browser. See
//! `docs/systems/clients.md`.
//!
//! `cargo run -p veyvox-page` builds it.

#[cfg(any(test, target_arch = "wasm32"))]
mod anchor;
#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(target_arch = "wasm32")]
mod calls;
#[cfg(target_arch = "wasm32")]
mod films;
#[cfg(any(test, target_arch = "wasm32"))]
mod found;
#[cfg(target_arch = "wasm32")]
mod log;
#[cfg(any(test, target_arch = "wasm32"))]
mod machine;
#[cfg(any(test, target_arch = "wasm32"))]
mod moment;
#[cfg(target_arch = "wasm32")]
mod page;
#[cfg(target_arch = "wasm32")]
mod pages;
#[cfg(any(test, target_arch = "wasm32"))]
#[cfg_attr(
    not(target_arch = "wasm32"),
    expect(dead_code, reason = "only a browser makes them smaller")
)]
mod pictures;
#[cfg(any(test, target_arch = "wasm32"))]
mod queue;
#[cfg(any(test, target_arch = "wasm32"))]
mod stats;
#[cfg(any(test, target_arch = "wasm32"))]
mod text;

#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast as _;

    match web_sys::js_sys::global().dyn_into() {
        Ok(worker) => pages::work(&worker),
        Err(_) => wasm_bindgen_futures::spawn_local(page::open()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("this is a page: `cargo run -p veyvox-page` builds it for browsers");
}
