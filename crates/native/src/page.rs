//! The user interface as a page that the app draws itself.

use std::sync::Arc;

use blitz_dom::{DocumentConfig, StyleThreading};
use blitz_html::HtmlProvider;
use blitz_traits::{
    navigation::{NavigationOptions, NavigationProvider},
    net::Method,
};
use dioxus::prelude::*;
use dioxus_native::{
    Color, CompositeAlphaMode, DioxusDocument, DioxusNativeWindowRenderer, RendererOptions,
};
use veyvox_ui::{App, STYLE};

use crate::resources::{BASE, Resources};

/// What shows before the first picture: the darkest surface of the design.
const BACKGROUND: Color = Color::from_rgb8(0x0f, 0x0f, 0x14);

/// The user interface, before anything draws it. Links lead to `open_link`,
/// never to another page in the window.
#[must_use]
pub fn document(page: VirtualDom, resources: Resources, open_link: fn(&str)) -> DioxusDocument {
    DioxusDocument::new(
        page,
        DocumentConfig {
            base_url: Some(BASE.to_owned()),
            net_provider: Some(Arc::new(resources)),
            navigation_provider: Some(Arc::new(Links(open_link))),
            html_parser_provider: Some(Arc::new(HtmlProvider)),
            style_threading: StyleThreading::Parallel,
            ..DocumentConfig::default()
        },
    )
}

/// What draws a window. `alpha` says how what is behind it is seen, if it is.
#[must_use]
pub fn renderer(alpha: Option<CompositeAlphaMode>) -> DioxusNativeWindowRenderer {
    DioxusNativeWindowRenderer::with_options(RendererOptions {
        base_color: Some(BACKGROUND),
        alpha_mode: alpha,
    })
}

/// The user interface with its styles.
#[component]
pub fn Page() -> Element {
    rsx! {
        style { {STYLE} }
        App {}
    }
}

struct Links(fn(&str));

impl NavigationProvider for Links {
    fn navigate_to(&self, options: NavigationOptions) {
        if options.method == Method::GET {
            (self.0)(options.url.as_str());
        }
    }
}
