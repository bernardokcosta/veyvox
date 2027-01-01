//! The menu of a text: what is written in a field, or selected on the page.

use std::rc::Rc;

use dioxus::prelude::*;

use super::{Item, Layers, Menu, use_layers, use_menu};
use crate::{
    host::{Host, TextEdit, TextSpot, use_host},
    measure,
    texts::{Texts, use_texts},
};

/// Everything a field can have in its menu, in groups.
const EDITS: [&[(TextEdit, &str)]; 2] = [
    &[
        (TextEdit::Undo, "native:context.undo"),
        (TextEdit::Redo, "native:context.redo"),
    ],
    &[
        (TextEdit::Cut, "native:context.cut"),
        (TextEdit::Copy, "native:context.copy"),
        (TextEdit::Paste, "native:context.paste"),
        (TextEdit::SelectAll, "native:context.selectAll"),
    ],
];

/// Opens that menu where somebody asks for one, if nothing else has a menu there.
#[derive(Clone)]
pub(crate) struct TextMenu {
    host: Rc<dyn Host>,
    layers: Layers,
    menu: Menu,
    texts: Texts,
}

pub(crate) fn use_text_menu() -> TextMenu {
    TextMenu {
        host: use_host(),
        layers: use_layers(),
        menu: use_menu(),
        texts: use_texts(),
    }
}

impl TextMenu {
    pub(crate) fn open(&self, event: &MouseEvent) {
        if !event.default_action_enabled() {
            return;
        }
        let Some(page) = self.layers.page() else {
            return;
        };
        let point = measure::point(event);
        let items = match self.host.text_at(&page, point.x, point.y) {
            None => return,
            Some(TextSpot::Selected(text)) => {
                let host = Rc::clone(&self.host);
                let copy = self.texts.get("native:context.copy");
                vec![line(copy, true, move || host.copy(text.clone()))]
            }
            Some(TextSpot::Field { possible, edit }) => {
                let focus = Rc::clone(&edit);
                self.layers.give_instead(Rc::new(move || focus(None)));
                self.edits(&possible, &edit)
            }
        };
        self.menu.open(event, items);
    }

    fn edits(&self, possible: &[TextEdit], edit: &Rc<dyn Fn(Option<TextEdit>)>) -> Vec<Item> {
        let mut items = Vec::new();
        for group in EDITS {
            items.push(Item::Line);
            for (what, key) in group {
                let (layers, edit, what) = (self.layers, Rc::clone(edit), *what);
                // The menu has the focus until it is closed.
                let act = move || {
                    let edit = Rc::clone(&edit);
                    layers.give_instead(Rc::new(move || edit(Some(what))));
                };
                let is_possible = possible.contains(&what);
                items.push(line(self.texts.get(key), is_possible, act));
            }
        }
        items
    }
}

fn line(label: String, is_possible: bool, act: impl Fn() + 'static) -> Item {
    Item::Action {
        label,
        icon: None,
        is_crossed: false,
        is_danger: false,
        is_off: !is_possible,
        question: None,
        act: Rc::new(act),
    }
}
