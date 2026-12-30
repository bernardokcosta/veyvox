//! Where nothing is drawn, so that what lies behind the window is seen.

use anyrender::{AntiAliasing, PaintScene as _, RenderContext, Scene};
use blitz_dom::node::{ComputedStyles, Widget};
use dioxus::prelude::*;
use dioxus_native::CustomWidgetAttr;
use peniko::{
    BlendMode, Color, Compose, Fill, Mix,
    kurbo::{Affine, Rect},
};

/// A hole as large as what it is in.
#[component]
pub(super) fn Hole() -> Element {
    let widget = use_hook(|| CustomWidgetAttr::new(Nothing));
    rsx! {
        object {
            "data": widget,
            // What is pressed is what it is in: a widget keeps the clicks for itself.
            style: "display:block;width:100%;height:100%;pointer-events:none",
        }
    }
}

struct Nothing;

impl Widget for Nothing {
    fn paint(
        &mut self,
        _: &mut dyn RenderContext,
        _: &ComputedStyles,
        width: u32,
        height: u32,
        _: f64,
    ) -> Scene {
        let all = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
        let takes_away = BlendMode::new(Mix::Normal, Compose::DestOut);
        let mut scene = Scene::new();
        scene.push_layer(
            Fill::NonZero,
            takes_away,
            1.0,
            Affine::IDENTITY,
            &all,
            None,
            None,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::BLACK,
            None,
            &all,
            AntiAliasing::default(),
        );
        scene.pop_layer();
        scene
    }
}
