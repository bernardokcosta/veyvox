//! The menu of a right click.

use std::{rc::Rc, time::Duration};

use dioxus::{core::Task, prelude::*};
use veyvox_client::time::sleep;

use super::{Align, At, Floating, Handle, Sheet, Side};
use crate::{
    layout::use_layout,
    measure,
    parts::{Crossed, Icon},
    texts::use_texts,
};

/// A menu inside of a menu waits this long before it opens or closes.
const HOVER: Duration = Duration::from_millis(150);

const ITEM: &str = "w-full min-h-8 text-left px-2.5 py-1.5 text-sm rounded-lg flex items-center gap-3 outline-none transition-colors touch:min-h-11";
/// Between groups of lines.
const SEPARATOR: &str = "h-px bg-tint/[0.06] my-1.5 mx-1";
const CHECK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";

type Act = Rc<dyn Fn()>;

/// A line of a menu. What it does must not need the component that opened it for longer
/// than that is on the screen: the menu goes with it.
#[derive(Clone)]
pub(crate) enum Item {
    Action {
        label: String,
        icon: Option<&'static str>,
        /// Whether a line goes through the icon.
        is_crossed: bool,
        is_danger: bool,
        is_off: bool,
        /// What it says instead once it was chosen. Only then it is done.
        question: Option<String>,
        act: Act,
    },
    Check {
        label: String,
        is_on: Memo<bool>,
        act: Rc<dyn Fn(bool)>,
    },
    More {
        label: String,
        icon: Option<&'static str>,
        items: Vec<Item>,
    },
    /// Draws itself. The menu closes when it says so.
    Own(Rc<dyn Fn(Callback<()>) -> Element>),
    Line,
}

/// Something that can be done.
pub(crate) fn action(label: String, icon: &'static str, act: impl Fn() + 'static) -> Item {
    Item::Action {
        label,
        icon: Some(icon),
        is_crossed: false,
        is_danger: false,
        is_off: false,
        question: None,
        act: Rc::new(act),
    }
}

impl Item {
    /// The same, in the colour of what cannot be undone.
    pub(crate) fn danger(mut self) -> Self {
        if let Self::Action { is_danger, .. } = &mut self {
            *is_danger = true;
        }
        self
    }

    /// The same, but it has to be chosen twice: the second time it says this.
    pub(crate) fn asks(mut self, text: String) -> Self {
        if let Self::Action { question, .. } = &mut self {
            *question = Some(text);
        }
        self
    }

    /// Does it, if it does not ask first. Whether it was done.
    fn choose(&self, is_asked: bool) -> bool {
        match self {
            Self::Action { act, question, .. } if is_asked || question.is_none() => {
                act();
                true
            }
            _ => false,
        }
    }

    /// The same, with a line through its icon.
    pub(crate) fn crossed_if(mut self, is_so: bool) -> Self {
        if let Self::Action { is_crossed, .. } = &mut self {
            *is_crossed = is_so;
        }
        self
    }

    /// The same, but it cannot be done now.
    pub(crate) fn off_if(mut self, is_so: bool) -> Self {
        if let Self::Action { is_off, .. } = &mut self {
            *is_off = is_so;
        }
        self
    }

    const fn can_be_chosen(&self) -> bool {
        match self {
            Self::Action { is_off, .. } => !*is_off,
            Self::Check { .. } | Self::More { .. } => true,
            Self::Own(_) | Self::Line => false,
        }
    }
}

/// Without lines at the ends and without two next to each other.
fn tidy(items: Vec<Item>) -> Vec<Item> {
    let mut tidy: Vec<Item> = Vec::with_capacity(items.len());
    for item in items {
        let is_line = matches!(item, Item::Line);
        if !is_line || !matches!(tidy.last(), None | Some(Item::Line)) {
            tidy.push(item);
        }
    }
    if matches!(tidy.last(), Some(Item::Line)) {
        tidy.pop();
    }
    tidy
}

/// The next thing that can be chosen, going round at the ends.
fn step(items: &[Item], from: Option<usize>, is_down: bool) -> Option<usize> {
    let count = items.len();
    (1..=count)
        .map(|distance| match (from, is_down) {
            (Some(from), true) => (from + distance) % count,
            (Some(from), false) => (from + count - distance) % count,
            (None, true) => distance - 1,
            (None, false) => count - distance,
        })
        .find(|&index| items[index].can_be_chosen())
}

#[derive(Clone)]
struct Open {
    /// Who opened it.
    owner: u64,
    at: At,
    items: Vec<Item>,
}

/// The one menu that can be open.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Menus {
    open: Signal<Option<Open>>,
    next: Signal<u64>,
}

impl PartialEq for Open {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl Menus {
    pub(crate) fn new() -> Self {
        Self {
            open: Signal::new(None),
            next: Signal::new(0),
        }
    }

    fn close(mut self) {
        if self.open.peek().is_some() {
            self.open.set(None);
        }
    }
}

/// Opens menus for one component, and closes them when that goes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Menu {
    menus: Menus,
    owner: u64,
}

impl Menu {
    /// Under the mouse.
    pub(crate) fn open(self, event: &MouseEvent, items: Vec<Item>) {
        event.prevent_default();
        event.stop_propagation();
        let point = measure::point(event);
        self.show(At::Point((point.x, point.y).into()), items);
    }

    /// Whether the open menu is one of this component. Whoever asks while drawing hears when
    /// that changes.
    pub(crate) fn is_open(self) -> bool {
        matches!(&*self.menus.open.read(), Some(open) if open.owner == self.owner)
    }

    pub(crate) fn close(self) {
        if self.is_open() {
            self.menus.close();
        }
    }

    /// Next to something.
    pub(crate) fn show(self, at: At, items: Vec<Item>) {
        let items = tidy(items);
        let mut open = self.menus.open;
        if !items.is_empty() {
            open.set(Some(Open {
                owner: self.owner,
                at,
                items,
            }));
        }
    }
}

pub(crate) fn use_menu() -> Menu {
    let mut menus: Menus = use_context();
    let owner = use_hook(|| {
        let owner = *menus.next.peek();
        menus.next.set(owner + 1);
        owner
    });
    use_drop(move || {
        let is_own = matches!(&*menus.open.peek(), Some(open) if open.owner == owner);
        if is_own {
            menus.close();
        }
    });
    Menu { menus, owner }
}

/// Where the open menu is. Once.
#[component]
pub(crate) fn MenuLayer() -> Element {
    let menus: Menus = use_context();
    let close = use_callback(move |()| menus.close());
    let layout = use_layout();
    let Some(Open { at, items, .. }) = menus.open.read().clone() else {
        return rsx! {};
    };
    if layout.is_pocket() {
        return rsx! {
            SheetMenu { items: Items(items), onclose: close }
        };
    }
    rsx! {
        Floating { at, side: Side::Below, align: Align::Start, ondismiss: close,
            Panel { items: Items(items), takes_focus: true, onclose: close, onback: close }
        }
    }
}

const SHEET_ITEM: &str =
    "w-full flex items-center gap-3 text-left px-5 py-3 text-sm disabled:opacity-50";
const BACK: &str = "M20 11H7.83l5.59-5.59L12 4l-8 8 8 8 1.41-1.41L7.83 13H20v-2z";

/// The same on a phone. A menu inside of it takes its place.
#[component]
fn SheetMenu(items: Items, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let mut inside = use_signal(|| None::<usize>);
    let Items(items) = items;
    let (name, shown) = match inside().and_then(|index| items.get(index)) {
        Some(Item::More { label, items, .. }) => (Some(label.clone()), tidy(items.clone())),
        _ => (None, items),
    };
    let is_inside = name.is_some();
    rsx! {
        Sheet {
            name: name.clone(),
            onclose,
            onback: move |()| {
                if inside.take().is_none() {
                    onclose.call(());
                }
            },
            div { role: "menu", "aria-label": name, oncontextmenu: move |event| event.prevent_default(),
                if is_inside {
                    button {
                        r#type: "button",
                        role: "menuitem",
                        class: "{SHEET_ITEM} text-txt-secondary",
                        onclick: move |_| inside.set(None),
                        Icon { shape: BACK, size: 16, class: "flex-shrink-0" }
                        span { {texts.get("common:actions.back")} }
                    }
                }
                div { class: "py-1",
                    for (index , item) in shown.into_iter().enumerate() {
                        SheetLine {
                            key: "{name.is_some()}-{index}",
                            item: Items(vec![item]),
                            onopen: move |()| inside.set(Some(index)),
                            onclose,
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn SheetLine(item: Items, onopen: Callback<()>, onclose: Callback<()>) -> Element {
    let mut is_asked = use_signal(|| false);
    let Items(mut item) = item;
    let chosen = item[0].clone();
    match item.remove(0) {
        Item::Line => rsx! {
            div { role: "separator", class: SEPARATOR }
        },
        Item::Own(draw) => draw(onclose),
        Item::Action {
            label,
            icon,
            is_crossed,
            is_danger,
            is_off,
            question,
            ..
        } => rsx! {
            button {
                r#type: "button",
                role: "menuitem",
                class: "{SHEET_ITEM}",
                class: if is_danger { "text-txt-danger" } else { "text-txt-primary" },
                disabled: is_off,
                onclick: move |_| {
                    if chosen.choose(is_asked()) {
                        onclose.call(());
                    } else {
                        is_asked.set(true);
                    }
                },
                if let Some(shape) = icon {
                    Crossed { shapes: vec![shape], is_off: is_crossed, size: 20 }
                }
                span { {question.filter(|_| is_asked()).unwrap_or(label)} }
            }
        },
        Item::Check { label, is_on, act } => rsx! {
            button {
                r#type: "button",
                role: "menuitemcheckbox",
                "aria-checked": "{is_on}",
                class: "{SHEET_ITEM} text-txt-primary",
                onclick: move |_| act(!is_on.peek().to_owned()),
                span { class: "flex-1", {label} }
                div {
                    class: "w-5 h-5 rounded border flex items-center justify-center transition-colors",
                    class: if is_on() { "bg-accent-primary border-accent-primary text-white" } else { "border-txt-tertiary" },
                    if is_on() {
                        Icon { shape: CHECK, size: 12 }
                    }
                }
            }
        },
        Item::More { label, icon, .. } => rsx! {
            button {
                r#type: "button",
                role: "menuitem",
                "aria-haspopup": "menu",
                class: "{SHEET_ITEM} text-txt-primary",
                onclick: move |_| onopen.call(()),
                if let Some(shape) = icon {
                    Icon { shape, size: 20 }
                }
                span { class: "flex-1", {label} }
                span { class: "text-txt-tertiary text-sm", "\u{203a}" }
            }
        },
    }
}

#[derive(Clone)]
struct Items(Vec<Item>);

impl PartialEq for Items {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

/// A list of things to choose from, with the mouse or the keys.
#[component]
fn Panel(
    items: Items,
    takes_focus: bool,
    onclose: Callback<()>,
    /// Goes back to the menu this one belongs to.
    onback: Callback<()>,
) -> Element {
    let Items(items) = items;
    let mut chosen = use_signal(|| None::<usize>);
    let mut opened = use_signal(|| None::<usize>);
    // The one that asks whether it is meant.
    let mut asked = use_signal(|| None::<usize>);
    let keys = items.clone();
    let choose = move |event: KeyboardEvent| {
        match event.key() {
            Key::Named(key @ (NamedKey::ArrowDown | NamedKey::ArrowUp)) => {
                let next = step(&keys, *chosen.peek(), key == NamedKey::ArrowDown);
                chosen.set(next);
            }
            Key::Named(NamedKey::ArrowRight) => {
                if let Some(index) = *chosen.peek()
                    && matches!(keys[index], Item::More { .. })
                {
                    opened.set(Some(index));
                }
            }
            Key::Named(NamedKey::ArrowLeft) => onback.call(()),
            Key::Named(NamedKey::Enter) => match (*chosen.peek()).map(|index| &keys[index]) {
                Some(action @ Item::Action { .. }) => {
                    if action.choose(*asked.peek() == *chosen.peek()) {
                        onclose.call(());
                    } else {
                        asked.set(*chosen.peek());
                    }
                }
                Some(Item::Check { is_on, act, .. }) => act(!is_on()),
                Some(Item::More { .. }) => opened.set(*chosen.peek()),
                _ => {}
            },
            Key::Named(NamedKey::Escape) if !takes_focus => onback.call(()),
            _ => return,
        }
        event.prevent_default();
        event.stop_propagation();
    };
    rsx! {
        div {
            role: "menu",
            tabindex: "-1",
            class: "min-w-[208px] max-w-[calc(100vw-16px)] p-1.5 glass rounded-xl animate-fade-in max-h-[calc(100vh-16px)] overflow-y-auto scrollbar-thin outline-none",
            onmounted: move |event| async move {
                if takes_focus {
                    // Fails only if it is closed already.
                    let _ = event.set_focus(true).await;
                }
            },
            onkeydown: choose,
            oncontextmenu: move |event| event.prevent_default(),
            for (index , item) in items.into_iter().enumerate() {
                Line {
                    key: "{index}",
                    item: Items(vec![item]),
                    is_chosen: chosen() == Some(index),
                    is_open: opened() == Some(index),
                    is_asked: asked() == Some(index),
                    onask: move |()| asked.set(Some(index)),
                    onopen: move |is_open: bool| opened.set(is_open.then_some(index)),
                    onclose,
                }
            }
        }
    }
}

const fn colors(is_chosen: bool, is_danger: bool) -> &'static str {
    match (is_chosen, is_danger) {
        (false, false) => "text-txt-secondary hover:bg-accent-primary hover:text-white",
        (true, false) => "bg-accent-primary text-white",
        (false, true) => "text-txt-danger hover:bg-accent-rose hover:text-on-accent",
        (true, true) => "bg-accent-rose text-on-accent",
    }
}

#[component]
fn Line(
    item: Items,
    is_chosen: bool,
    is_open: bool,
    /// It was chosen once, and says what it asks.
    is_asked: bool,
    onask: Callback<()>,
    onopen: Callback<bool>,
    onclose: Callback<()>,
) -> Element {
    let mut anchor = use_signal(|| None::<Handle>);
    let mut waiting = use_signal(|| None::<Task>);
    // With the mouse a menu inside of this one opens and closes a little later.
    let turn = use_callback(move |is_open: bool| {
        if let Some(task) = waiting.take() {
            task.cancel();
        }
        waiting.set(Some(spawn(async move {
            sleep(HOVER).await;
            onopen.call(is_open);
        })));
    });
    let stay = use_callback(move |()| {
        if let Some(task) = waiting.take() {
            task.cancel();
        }
    });
    let Items(mut item) = item;
    let chosen = item[0].clone();
    match item.remove(0) {
        Item::Line => rsx! {
            div { role: "separator", class: SEPARATOR }
        },
        Item::Own(draw) => draw(onclose),
        Item::Action {
            label,
            icon,
            is_crossed,
            is_danger,
            is_off,
            question,
            ..
        } => {
            let colors = if is_off {
                "text-txt-secondary opacity-50 cursor-default"
            } else {
                colors(is_chosen || is_asked, is_danger)
            };
            let label = question.filter(|_| is_asked).unwrap_or(label);
            rsx! {
            button {
                r#type: "button",
                role: "menuitem",
                class: "{ITEM} {colors}",
                disabled: is_off,
                onclick: move |event| {
                    event.stop_propagation();
                    if chosen.choose(is_asked) {
                        onclose.call(());
                    } else {
                        onask.call(());
                    }
                },
                if let Some(shape) = icon {
                    Crossed { shapes: vec![shape], is_off: is_crossed, size: 18 }
                }
                span { class: "min-w-0", {label} }
            }
            }
        }
        Item::Check { label, is_on, act } => rsx! {
            button {
                r#type: "button",
                role: "menuitemcheckbox",
                "aria-checked": "{is_on}",
                class: "{ITEM} {colors(is_chosen, false)}",
                onclick: move |event| {
                    event.stop_propagation();
                    act(!is_on.peek().to_owned());
                },
                span { class: "flex-1", {label} }
                div {
                    class: "w-4 h-4 rounded border flex items-center justify-center transition-colors",
                    class: if is_on() { "bg-accent-primary border-accent-primary text-white" } else { "border-txt-tertiary" },
                    if is_on() {
                        Icon { shape: CHECK, size: 10 }
                    }
                }
            }
        },
        Item::More { label, icon, items } => rsx! {
            button {
                r#type: "button",
                role: "menuitem",
                "aria-haspopup": "menu",
                "aria-expanded": "{is_open}",
                class: "{ITEM} {colors(is_chosen, false)}",
                onmounted: move |event| anchor.set(Some(Handle(event.data()))),
                onmouseenter: move |_| turn.call(true),
                onmouseleave: move |_| turn.call(false),
                onclick: move |event| {
                    event.stop_propagation();
                    stay.call(());
                    onopen.call(!is_open);
                },
                if let Some(shape) = icon {
                    Icon { shape, size: 18 }
                }
                span { class: "flex-1", {label} }
                span { class: "text-txt-tertiary text-xs ml-auto", "\u{203a}" }
            }
            if let (true, Some(anchor)) = (is_open, anchor()) {
                Floating {
                    at: At::Element(anchor),
                    side: Side::Right,
                    align: Align::Start,
                    gap: 4.0,
                    ondismiss: move |()| onopen.call(false),
                    div {
                        onmouseenter: move |_| stay.call(()),
                        onmouseleave: move |_| turn.call(false),
                        Panel {
                            items: Items(tidy(items)),
                            takes_focus: is_chosen,
                            onclose,
                            onback: move |()| onopen.call(false),
                        }
                    }
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(label: &str) -> Item {
        action(label.to_owned(), "", || {})
    }

    fn shape(items: &[Item]) -> String {
        items
            .iter()
            .map(|item| match item {
                Item::Line => "-",
                Item::Action { label, .. } => label,
                _ => "?",
            })
            .collect()
    }

    #[test]
    fn what_asks_is_only_done_the_second_time() {
        let count = Rc::new(std::cell::Cell::new(0));
        let counted = Rc::clone(&count);
        let item = action("delete".to_owned(), "", move || {
            counted.set(counted.get() + 1);
        });

        assert!(item.choose(false));
        let item = item.asks("sure?".to_owned());
        assert!(!item.choose(false));
        assert_eq!(count.get(), 1);
        assert!(item.choose(true));
        assert_eq!(count.get(), 2);
    }

    #[test]
    fn lines_are_only_between_things() {
        let items = vec![
            Item::Line,
            some("a"),
            Item::Line,
            Item::Line,
            some("b"),
            Item::Line,
        ];

        assert_eq!(shape(&tidy(items)), "a-b");
    }

    #[test]
    fn the_keys_go_round_and_skip_what_cannot_be_chosen() {
        let items = [some("a"), Item::Line, some("b").off_if(true), some("c")];

        assert_eq!(step(&items, None, true), Some(0));
        assert_eq!(step(&items, Some(0), true), Some(3));
        assert_eq!(step(&items, Some(3), true), Some(0));
        assert_eq!(step(&items, None, false), Some(3));
        assert_eq!(step(&items, Some(0), false), Some(3));
        assert_eq!(step(&[Item::Line], None, true), None);
    }
}
