//! A page as a part of the app.

use std::{rc::Rc, time::Duration};

use dioxus::{html::input_data::MouseButtonSet, prelude::*};
use veyvox_client::time::sleep;
use veyvox_pages::engine::{Input, PageCanvas, Spot};

use super::{
    Hold, Page,
    keyboard::{Clicks, button, distance, held, key, spot},
};
use crate::{
    calls::{CallKeys, use_look},
    host::{FRAME, now_ms, use_host},
    layers::{Above, Kind, use_layers},
    watched::use_watched,
};

/// How soon a page has the keyboard back after somebody pressed a button of the app.
const RETURN: Duration = Duration::from_millis(200);
/// More than any screen shows. The host knows how many this one does.
const MOST_PICTURES: u32 = 240;

/// A page, as large as what it is in, or as the whole screen if it wants that.
#[component]
pub(crate) fn PageView(
    page: Page,
    /// What it is, for whoever cannot see it.
    title: String,
    /// Whether it gets the keyboard back from whatever else had it, as long as nobody writes
    /// there. For what is played.
    keeps_keyboard: ReadSignal<bool>,
    /// Whether the wheel is for the page. Otherwise it is for what the page is in, as in a
    /// browser with a page that has nothing to scroll.
    has_wheel: bool,
) -> Element {
    let look = use_look();
    let mut fills_screen = look.has_page;
    let needs_input = use_hook(|| page.library.peek().needs_input());
    // An iframe does it without the app.
    let is_full = use_memo(move || needs_input && page.look().is_full);
    use_effect(move || {
        let is_full = is_full();
        if *fills_screen.peek() != is_full {
            fills_screen.set(is_full);
            // Whatever shows it now is new, and somebody was just there.
            page.focus();
        }
    });
    // Escape ended it, or the system did.
    use_effect(move || {
        if !fills_screen() && *is_full.peek() {
            page.input(Input::Shrink);
        }
    });
    use_drop(move || {
        if *is_full.peek() {
            fills_screen.set(false);
        }
    });
    if is_full() {
        return rsx! {
            Above { kind: Kind::Drag, ondismiss: move |()| fills_screen.set(false),
                div { class: "fixed inset-0 z-[300] bg-black", Body { page, title, keeps_keyboard, has_wheel } }
            }
        };
    }
    rsx! {
        Body { page, title, keeps_keyboard, has_wheel }
    }
}

/// The page itself. It is made as large as it is shown.
#[component]
fn Body(page: Page, title: String, keeps_keyboard: ReadSignal<bool>, has_wheel: bool) -> Element {
    let host = use_host();
    let screen = use_hook(|| page.new_screen());
    let mut element = use_signal(|| None::<Rc<MountedData>>);
    let mut room = use_signal(|| None::<PageCanvas>);
    let window = Rc::clone(&host);
    let window = use_watched(move || window.window());
    let is_visible = use_memo(move || window.read().is_visible);
    use_effect(move || {
        let _ = page.id.read();
        page.draw(screen, room().filter(|_| is_visible()));
    });
    use_drop(move || page.draw(screen, None));
    let library = page.library.peek().clone();
    // Whoever hears the keyboard without the app keeps it there, too.
    let mut heard = use_signal(|| 0);
    use_effect(move || {
        let library = page.library.peek();
        if let Some(id) = (page.id)().filter(|_| !library.needs_input()) {
            library.pages.keep_focus(id, keeps_keyboard());
            let calls = (page.calls)();
            if *heard.peek() != calls {
                heard.set(calls);
                page.input(Input::Focus(true));
            }
        }
    });
    let id = *page.id.read();
    let shown = id.map(|id| library.pages.view(id));
    rsx! {
        div {
            class: "relative w-full h-full overflow-hidden",
            onmounted: move |event| element.set(Some(event.data())),
            onresize: move |event| {
                let (Ok(size), Some(element)) = (event.get_border_box_size(), &*element.peek()) else {
                    return;
                };
                let next = canvas((size.width, size.height), host.pixels(element));
                if *room.peek() != next {
                    room.set(next);
                }
            },
            {shown}
            if library.needs_input() {
                Hands { page, title, keeps_keyboard, has_wheel }
            }
        }
    }
}

/// How a page is made that has so much room, in pixels of the app.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "no screen has so many pixels, and none less than nothing"
)]
fn canvas((width, height): (f64, f64), scale: f64) -> Option<PageCanvas> {
    let pixels = |side: f64| (side * scale).round().max(0.0) as u32;
    let (width, height) = (pixels(width), pixels(height));
    (width > 0 && height > 0).then_some(PageCanvas {
        width,
        height,
        scale,
        rate: MOST_PICTURES,
        screen: None,
        in_memory: false,
    })
}

/// Where the mouse was seen last.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Pointer {
    in_window: Spot,
    on_page: Spot,
}

impl Pointer {
    fn of(event: &MouseData) -> Self {
        Self {
            in_window: spot(event.client_coordinates()),
            on_page: spot(event.element_coordinates()),
        }
    }

    /// Where the page begins in the window.
    fn corner(self) -> Spot {
        Spot {
            x: self.in_window.x - self.on_page.x,
            y: self.in_window.y - self.on_page.y,
        }
    }

    /// The same for something that is heard outside of the page.
    fn from(event: &MouseData, corner: Spot) -> Self {
        let in_window = spot(event.client_coordinates());
        Self {
            in_window,
            on_page: Spot {
                x: in_window.x - corner.x,
                y: in_window.y - corner.y,
            },
        }
    }
}

/// Hears the mouse and the keyboard over a page, and hands them on.
#[component]
fn Hands(page: Page, title: String, keeps_keyboard: ReadSignal<bool>, has_wheel: bool) -> Element {
    let host = use_host();
    let layers = use_layers();
    let look = use_look();
    let call_keys = use_context::<CallKeys>();
    let mut field = use_signal(|| None::<Rc<MountedData>>);
    let mut has_keyboard = use_signal(|| false);
    let mut pointer = use_signal(Pointer::default);
    let mut clicks = use_signal(Clicks::default);
    // Where the page begins, while a button is held. It hears the mouse wherever that is.
    let mut pressed = use_signal(|| None::<Spot>);
    // Where somebody writes: what an input method offers belongs there.
    let mut caret = use_signal(Spot::default);

    let take_keyboard = use_callback(move |()| {
        let field = field.peek().clone();
        if let Some(field) = field {
            spawn(async move {
                sleep(FRAME).await;
                // Fails only if it is gone already.
                let _ = field.set_focus(true).await;
            });
        }
    });
    let mut heard = use_signal(|| 0);
    use_effect(move || {
        let calls = (page.calls)();
        if field.read().is_some() && *heard.peek() != calls {
            heard.set(calls);
            if !layers.has_window() {
                take_keyboard.call(());
            }
        }
    });
    // It has the keyboard again when the window goes that took it.
    use_effect(move || {
        let field = field.read().clone();
        layers.set_home(field.filter(|_| keeps_keyboard()));
    });
    use_drop(move || {
        if *keeps_keyboard.peek() {
            layers.set_home(None);
        }
        page.input(Input::Focus(false));
    });
    let writer = Rc::clone(&host);
    let lose_keyboard = use_callback(move |()| {
        has_keyboard.set(false);
        page.input(Input::Focus(false));
        if *keeps_keyboard.peek() {
            let writer = Rc::clone(&writer);
            spawn(async move {
                loop {
                    sleep(RETURN).await;
                    let is_over = *has_keyboard.peek() || !*keeps_keyboard.peek();
                    let own = field.peek().clone();
                    let Some(own) = own.filter(|_| !is_over) else {
                        return;
                    };
                    let is_busy = layers.has_window() || writer.is_writing(&own);
                    if writer.has_attention() && !is_busy {
                        return take_keyboard.call(());
                    }
                }
            });
        }
    });

    // The mouse is only for a page that somebody uses at the moment.
    let is_held =
        use_memo(move || page.look().wants_mouse && has_keyboard() && !layers.has_window());
    let holder = Rc::clone(&host);
    use_effect(move || {
        let is_held = is_held();
        let id = *page.id.peek();
        let hold = id.zip(field.peek().clone()).filter(|_| is_held);
        let hold = hold.map(|(page, field)| {
            let (scale, at) = (holder.pixels(&field), pointer.peek().in_window);
            Hold {
                page,
                x: at.x * scale,
                y: at.y * scale,
            }
        });
        page.library.peek().pages.hold_mouse(hold);
        if !is_held && page.look.peek().wants_mouse {
            page.input(Input::Release);
        }
    });
    use_drop(move || page.library.peek().pages.hold_mouse(None));

    let mut moved = move |at: Pointer, event: &MouseData| {
        pointer.set(at);
        let held = held(event.modifiers(), event.held_buttons());
        page.input(Input::Move(at.on_page, held));
    };
    let mut push = move |at: Pointer, event: &MouseData, is_down: bool| {
        pointer.set(at);
        let Some(button) = button(event.trigger_button()) else {
            return;
        };
        let count = if is_down {
            clicks.write().press(button, at.on_page, now_ms())
        } else {
            clicks.peek().count()
        };
        page.input(Input::Button {
            at: at.on_page,
            button,
            is_down,
            count,
            held: held(event.modifiers(), event.held_buttons()),
        });
    };
    let cursor = page.look().cursor.name();
    let Spot { x, y } = caret();
    rsx! {
        div {
            class: "absolute inset-0",
            style: "cursor:{cursor}",
            onmouseleave: move |_| {
                if pressed.peek().is_none() {
                    page.input(Input::Leave);
                }
            },
            onmousemove: move |event| {
                if pressed.peek().is_none() {
                    moved(Pointer::of(&event.data()), &event.data());
                }
            },
            onmousedown: move |event| {
                event.stop_propagation();
                event.prevent_default();
                layers.press_outside();
                call_keys.click(event.trigger_button());
                let at = Pointer::of(&event.data());
                caret.set(at.on_page);
                pressed.set(Some(at.corner()));
                take_keyboard.call(());
                push(at, &event.data(), true);
            },
            onclick: move |event| event.stop_propagation(),
            oncontextmenu: move |event| {
                event.stop_propagation();
                event.prevent_default();
            },
            onwheel: move |event| {
                if !has_wheel {
                    return;
                }
                event.stop_propagation();
                event.prevent_default();
                page.input(Input::Wheel {
                    at: pointer.peek().on_page,
                    by: distance(event.delta()),
                    held: held(event.modifiers(), MouseButtonSet::empty()),
                });
            },
            // Systems offer input methods only where there is a field.
            input {
                r#type: "text",
                class: "absolute w-px h-px opacity-0 p-0 outline-none pointer-events-none",
                style: "left:{x}px;top:{y}px",
                "aria-label": title,
                value: "",
                onmounted: move |event| field.set(Some(event.data())),
                onfocus: move |_| {
                    has_keyboard.set(true);
                    page.input(Input::Focus(true));
                },
                onblur: move |_| lose_keyboard.call(()),
                onkeydown: move |event| {
                    event.stop_propagation();
                    event.prevent_default();
                    call_keys.press(&event, false);
                    if event.key() == Key::Named(NamedKey::Escape) {
                        // As in a browser it first gives the mouse back, then the screen, and
                        // the page hears nothing of it.
                        if is_held() {
                            return page.input(Input::Release);
                        }
                        if look.escape() {
                            return;
                        }
                    }
                    let written = page.library.peek().pages.written();
                    page.input(key(&event.data(), true, written));
                },
                onkeyup: move |event| {
                    event.stop_propagation();
                    call_keys.release(&event);
                    page.input(key(&event.data(), false, None));
                },
                oninput: move |event| {
                    let text = event.value();
                    if let Some(field) = field.peek().as_ref().filter(|_| !text.is_empty()) {
                        page.input(Input::Write(text));
                        host.write(field, "", 0);
                    }
                },
            }
        }
        if let Some(corner) = pressed() {
            Above { kind: Kind::Drag, ondismiss: move |()| pressed.set(None),
                div {
                    class: "fixed inset-0 z-[400]",
                    style: "cursor:{cursor}",
                    onmousemove: move |event| {
                        // It was let go outside of the window.
                        if event.held_buttons().is_empty() {
                            pressed.set(None);
                        }
                        moved(Pointer::from(&event.data(), corner), &event.data());
                    },
                    onmousedown: move |event| {
                        event.stop_propagation();
                        event.prevent_default();
                        call_keys.click(event.trigger_button());
                        push(Pointer::from(&event.data(), corner), &event.data(), true);
                    },
                    onmouseup: move |event| {
                        event.stop_propagation();
                        call_keys.unclick(event.trigger_button());
                        push(Pointer::from(&event.data(), corner), &event.data(), false);
                        if event.held_buttons().is_empty() {
                            pressed.set(None);
                        }
                    },
                    oncontextmenu: move |event| {
                        event.stop_propagation();
                        event.prevent_default();
                    },
                    onwheel: move |event| {
                        event.stop_propagation();
                        page.input(Input::Wheel {
                            at: pointer.peek().on_page,
                            by: distance(event.delta()),
                            held: held(event.modifiers(), event.held_buttons()),
                        });
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_has_as_many_pixels_as_the_screen_there() {
        let made = canvas((400.0, 300.2), 1.5).unwrap();

        assert_eq!((made.width, made.height), (600, 450));
        assert_eq!(canvas((400.0, 0.0), 1.5), None);
    }
}
