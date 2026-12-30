//! Whoever reads the page aloud, such as `TalkBack`. Android asks what is in the view; the page
//! is described by the thread that draws it, and only after somebody asked.

use std::{
    collections::HashSet,
    sync::{Arc, LazyLock},
};

use accesskit::{
    Action, ActionHandler, ActionRequest, ActivationHandler, NodeId, TreeId, TreeUpdate,
};
use accesskit_android::{Adapter, PlatformAction, QueuedEvents};
use accesskit_xplat::WindowEvent;
use blitz_shell::{ReaderFrame, ScreenReader};
use jni::{
    Env,
    errors::Result,
    jni_sig, jni_str,
    objects::JObject,
    sys::{jfloat, jint},
};
use parking_lot::Mutex;
use peniko::Color;
use veyvox_java::{Question, bridge};

use crate::reading::name_messages;

/// More changes than this are not told one by one: nobody could listen to them.
const WAITING: usize = 32;

/// What Android calls the actions that are looked at here.
const ACTION_FOCUS: jint = 1;
const ACTION_LONG_CLICK: jint = 1 << 5;
const ACTION_READ: jint = 1 << 6;
const ACTION_READ_NO_MORE: jint = 1 << 7;

/// What is known of the page, and what Android was not told yet. There is one page.
struct Spoken {
    adapter: Option<Adapter>,
    changes: Vec<QueuedEvents>,
    /// What has a menu, which a finger opens that rests on it.
    with_menu: HashSet<NodeId>,
    /// What is being read.
    read: Option<NodeId>,
    color: Color,
    width: f64,
}

static SPOKEN: LazyLock<Mutex<Spoken>> = LazyLock::new(|| {
    Mutex::new(Spoken {
        adapter: None,
        changes: Vec::new(),
        with_menu: HashSet::new(),
        read: None,
        // As Android has it, until it says something else.
        color: Color::from_rgba8(0x39, 0xb5, 0x00, 0xbf),
        width: 10.0,
    })
});

/// Hands on what somebody wants of the page.
struct Asking<'a>(&'a dyn Fn(WindowEvent));

impl ActivationHandler for Asking<'_> {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        (self.0)(WindowEvent::InitialTreeRequested);
        None
    }
}

impl ActionHandler for Asking<'_> {
    fn do_action(&mut self, request: ActionRequest) {
        (self.0)(WindowEvent::ActionRequested(request));
    }
}

/// Notes which part of the page a wish is about, and does nothing.
#[derive(Default)]
struct About(Option<NodeId>);

impl ActionHandler for About {
    fn do_action(&mut self, request: ActionRequest) {
        self.0 = Some(request.target_node);
    }
}

struct Teller;

impl ScreenReader for Teller {
    fn changed(&self, describe: &mut dyn FnMut() -> TreeUpdate) {
        let mut spoken = SPOKEN.lock();
        let Spoken {
            adapter, with_menu, ..
        } = &mut *spoken;
        let Some(adapter) = adapter else {
            return;
        };
        let changes = adapter.update_if_active(|| {
            let mut page = describe();
            *with_menu = with_menus(&page);
            name_messages(&mut page);
            page
        });
        let Some(changes) = changes else {
            return;
        };
        let is_first = spoken.changes.is_empty();
        if spoken.changes.len() < WAITING {
            spoken.changes.push(changes);
        }
        drop(spoken);
        if is_first {
            bridge::order(&Question::PageChanged);
        }
    }

    fn frame(&self) -> Option<ReaderFrame> {
        let spoken = SPOKEN.lock();
        Some(ReaderFrame {
            node: spoken.read?,
            color: spoken.color,
            width: spoken.width,
        })
    }
}

/// Has to come before there is a window.
pub(crate) fn begin() {
    blitz_shell::set_screen_reader(Box::new(Teller));
}

/// Nobody listens any more.
pub(crate) fn end() {
    let mut spoken = SPOKEN.lock();
    spoken.adapter = None;
    spoken.changes.clear();
    spoken.with_menu.clear();
    spoken.read = None;
}

/// How the frame around what is read looks.
pub(crate) fn draw_as(color: jint, width: jint) {
    let [alpha, red, green, blue] = color.to_be_bytes();
    let mut spoken = SPOKEN.lock();
    spoken.color = Color::from_rgba8(red, green, blue, alpha);
    spoken.width = f64::from(width);
}

fn with_menus(page: &TreeUpdate) -> HashSet<NodeId> {
    let nodes = page.nodes.iter();
    nodes
        .filter(|(_, node)| node.supports_action(Action::ShowContextMenu))
        .map(|(id, _)| *id)
        .collect()
}

/// Which part of the page Android means with a number. `accesskit` only tells whoever does
/// something with it.
fn part(adapter: &mut Adapter, focus: &PlatformAction, number: jint) -> Option<NodeId> {
    let mut about = About::default();
    adapter.perform_action(&mut about, number, focus);
    about.0
}

const fn wish(action: Action, node: NodeId) -> WindowEvent {
    WindowEvent::ActionRequested(ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: node,
        data: None,
    })
}

/// The part of the page with this number, for Android. `ask` hands on what the page is asked.
pub(crate) fn node<'local>(
    env: &mut Env<'local>,
    view: &JObject<'_>,
    number: jint,
    ask: &dyn Fn(WindowEvent),
) -> Result<JObject<'local>> {
    let focus = PlatformAction::from_java(env, ACTION_FOCUS, &JObject::null())?;
    let mut spoken = SPOKEN.lock();
    let Spoken {
        adapter, with_menu, ..
    } = &mut *spoken;
    let adapter = adapter.get_or_insert_default();
    let node = adapter.create_accessibility_node_info(&mut Asking(ask), env, view, number)?;
    let part = focus.and_then(|focus| part(adapter, &focus, number));
    if !node.is_null() && part.is_some_and(|part| with_menu.contains(&part)) {
        env.call_method(
            &node,
            jni_str!("setLongClickable"),
            jni_sig!((is_so: jboolean) -> void),
            &[true.into()],
        )?;
        env.call_method(
            &node,
            jni_str!("addAction"),
            jni_sig!((action: jint) -> void),
            &[ACTION_LONG_CLICK.into()],
        )?;
    }
    Ok(node)
}

/// The part that has the focus of this kind.
pub(crate) fn focus<'local>(
    env: &mut Env<'local>,
    view: &JObject<'_>,
    kind: jint,
    ask: &dyn Fn(WindowEvent),
) -> Result<JObject<'local>> {
    let mut spoken = SPOKEN.lock();
    let adapter = spoken.adapter.get_or_insert_default();
    adapter.find_focus(&mut Asking(ask), env, view, kind)
}

/// Does something with a part. Whether it can be done.
pub(crate) fn act(
    env: &mut Env<'_>,
    view: &JObject<'_>,
    number: jint,
    action: jint,
    more: &JObject<'_>,
    ask: &dyn Fn(WindowEvent),
) -> Result<bool> {
    let wanted = PlatformAction::from_java(env, action, more)?;
    let focus = PlatformAction::from_java(env, ACTION_FOCUS, &JObject::null())?;
    let (Some(wanted), Some(focus)) = (wanted, focus) else {
        return Ok(false);
    };
    let changes = {
        let mut spoken = SPOKEN.lock();
        let Spoken { adapter, read, .. } = &mut *spoken;
        let Some(adapter) = adapter else {
            return Ok(false);
        };
        if matches!(
            action,
            ACTION_READ | ACTION_READ_NO_MORE | ACTION_LONG_CLICK
        ) && let Some(part) = part(adapter, &focus, number)
        {
            if action == ACTION_LONG_CLICK {
                ask(wish(Action::ShowContextMenu, part));
                return Ok(true);
            }
            // `accesskit` tells nobody what is read, and the frame around it is drawn here.
            if action == ACTION_READ {
                *read = Some(part);
            } else if *read == Some(part) {
                *read = None;
            }
            ask(wish(Action::ScrollIntoView, part));
        }
        adapter.perform_action(&mut Asking(ask), number, &wanted)
    };
    raise(env, view, changes)
}

/// A finger looks for something, without pressing it.
pub(crate) fn hover(
    env: &mut Env<'_>,
    view: &JObject<'_>,
    action: jint,
    (x, y): (jfloat, jfloat),
    ask: &dyn Fn(WindowEvent),
) -> Result<bool> {
    let changes = {
        let mut spoken = SPOKEN.lock();
        let adapter = spoken.adapter.get_or_insert_default();
        adapter.on_hover_event(&mut Asking(ask), action, x, y)
    };
    raise(env, view, changes)
}

/// Tells Android what changed. On the main thread, as the others.
pub(crate) fn tell(env: &mut Env<'_>, view: &JObject<'_>) -> Result<()> {
    let changes = std::mem::take(&mut SPOKEN.lock().changes);
    for change in changes {
        change.raise(env, view)?;
    }
    Ok(())
}

/// Android may ask for something again while it hears this, so nothing is locked.
fn raise(env: &mut Env<'_>, view: &JObject<'_>, changes: Option<QueuedEvents>) -> Result<bool> {
    let Some(changes) = changes else {
        return Ok(false);
    };
    changes.raise(env, view)?;
    Ok(true)
}

/// The way of a wish to the page.
pub(crate) type Wish = Arc<WindowEvent>;
