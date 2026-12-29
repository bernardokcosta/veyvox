//! From an empty page to the user interface.

use std::rc::Rc;

use dioxus::prelude::*;
use dioxus_web::{Config, launch::launch_virtual_dom};
use veyvox_ui::{App, Engine, Films, Host, Pages};

use crate::{browser::Browser, calls::Calls, films::Cinema, log, pages::Frames};

/// Where the interface goes. It is in `index.html`.
const PLACE: &str = "page";

/// Opens it in the page that runs this.
pub(crate) async fn open() {
    log::begin();
    let browser = match Browser::here() {
        Ok(browser) => Rc::new(browser),
        Err(error) => {
            tracing::error!(?error, "this is no page of a browser that can be used");
            return;
        }
    };
    let calls = Rc::new(Calls::default());
    browser.begin(calls.is_busy()).await;

    let page = VirtualDom::new(App);
    page.provide_root_context(browser as Rc<dyn Host>);
    page.provide_root_context(calls as Rc<dyn Engine>);
    page.provide_root_context(Rc::new(Cinema::default()) as Rc<dyn Films>);
    page.provide_root_context(Rc::new(Frames::default()) as Rc<dyn Pages>);
    launch_virtual_dom(page, Config::new().rootname(PLACE));
}
