//! The end of a game that is not in the page: the same program, run by a worker.
//!
//! Its rules and its connection to the other players are here, so that nothing the interface
//! does holds them up. A game that asks for a port talks to this without the page between.

use std::{cell::RefCell, rc::Rc};

use tokio::sync::mpsc::{self, Sender, WeakSender};
use veyvox_client::link::http_client;
use veyvox_game_link::{Told, Wanted, has_direct_way, play};
use veyvox_pages::{
    bridge::{Game, Speaker, ToPage},
    engine::{GamePage, PageOrder},
};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use web_sys::{DedicatedWorkerGlobalScope, MessageChannel, MessageEvent, MessagePort};

use super::parcel::{About, Parcel, read_game, write_game};

/// What was said and the game did not look at yet. Whoever says more than this at once means
/// no harm to anybody but themselves: the rest is left out.
const SAID: usize = 1024;

/// Listens to the page until it says that the game is over.
pub(crate) fn begin(scope: &DedicatedWorkerGlobalScope) {
    let game = Rc::<RefCell<Option<Sender<Told>>>>::default();
    let own = scope.clone();
    let listener = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let Some(parcel) = Parcel::read(&event.data()) else {
            return;
        };
        match parcel.about {
            About::Start => {
                let started = start(&own, &parcel.json);
                if started.is_none() {
                    tracing::error!("no game that can be played");
                }
                game.replace(started);
            }
            // The game ends with it, and so does this.
            About::End => drop(game.take()),
            _ => {
                if let (Some(game), Some(told)) = (&*game.borrow(), read(parcel)) {
                    tell(game, told);
                }
            }
        }
    });
    scope.set_onmessage(Some(listener.as_ref().unchecked_ref()));
    // As long as the worker is there.
    listener.forget();
    post(scope, Parcel::new(About::Ready, String::new()));
}

fn read(parcel: Parcel) -> Option<Told> {
    match parcel.about {
        About::Game => Some(Told::Said(Speaker::Game, parcel.json, parcel.bytes)),
        About::Page => Some(Told::Said(Speaker::Page, parcel.json, parcel.bytes)),
        About::Order => match serde_json::from_str(&parcel.json).ok()? {
            PageOrder::Fact(_, fact) => Some(Told::Learned(fact)),
            PageOrder::Answer(_, answer) => Some(Told::Answered(answer)),
            PageOrder::Admission(_, admission) => Some(Told::Admitted(admission)),
            _ => None,
        },
        _ => None,
    }
}

fn tell(game: &Sender<Told>, told: Told) {
    if game.try_send(told).is_err() {
        tracing::warn!("a game says too much");
    }
}

fn post(scope: &DedicatedWorkerGlobalScope, parcel: Parcel) {
    let (parts, transferred) = parcel.write();
    if let Err(error) = scope.post_message_with_transfer(&parts, &transferred) {
        tracing::warn!(?error, "the page hears nothing");
    }
}

/// Begins to play. The game ends when what is given back is dropped.
fn start(scope: &DedicatedWorkerGlobalScope, page: &str) -> Option<Sender<Told>> {
    let page: GamePage = serde_json::from_str(page).ok()?;
    let server = page.server.parse().ok()?;
    let http = http_client().ok()?;
    let (sender, told) = mpsc::channel(SAID);
    let voice = Voice {
        scope: scope.clone(),
        // Its own way back in must not keep the game from ending.
        game: sender.downgrade(),
        port: RefCell::default(),
    };
    let scope = scope.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let game = Game::new(page, !has_direct_way());
        play(game, server, http, told, |wanted| voice.say(wanted)).await;
        scope.close();
    });
    Some(sender)
}

/// What a game that asked for a port talks to.
struct Port {
    port: MessagePort,
    _listener: Closure<dyn FnMut(MessageEvent)>,
}

impl Drop for Port {
    fn drop(&mut self) {
        // It is not closed: what was said last is still on its way.
        self.port.set_onmessage(None);
    }
}

/// Says to the page and to the game what the game's rules say.
struct Voice {
    scope: DedicatedWorkerGlobalScope,
    game: WeakSender<Told>,
    port: RefCell<Option<Port>>,
}

impl Voice {
    fn say(&self, wanted: Wanted) {
        match wanted {
            Wanted::Wish(wish) => {
                if let Ok(json) = serde_json::to_string(&wish) {
                    post(&self.scope, Parcel::new(About::Wish, json));
                }
            }
            // Players who are connected directly need the page, which is all that can do that.
            Wanted::Page(ToPage::Open {
                message,
                port: true,
                direct: None,
            }) => match self.open() {
                Ok(port) => {
                    let mut parcel = to_page(ToPage::Tell { message });
                    parcel.port = Some(port);
                    post(&self.scope, parcel);
                }
                Err(error) => tracing::error!(?error, "no port for a game"),
            },
            Wanted::Page(ToPage::Shut) => {
                self.port.take();
                post(&self.scope, to_page(ToPage::Shut));
            }
            Wanted::Page(message @ ToPage::Pass { .. }) => {
                let (json, bytes) = message.write();
                let parcel = Parcel {
                    bytes,
                    ..Parcel::new(About::ToPage, json)
                };
                if let Some(port) = &*self.port.borrow() {
                    if let Err(error) = pass(&port.port, parcel) {
                        tracing::warn!(?error, "a game hears nothing");
                    }
                    return;
                }
                post(&self.scope, parcel);
            }
            Wanted::Page(message) => post(&self.scope, to_page(message)),
        }
    }

    /// Makes a port, and gives the end for the game.
    fn open(&self) -> Result<MessagePort, JsValue> {
        let channel = MessageChannel::new()?;
        let own = channel.port1();
        let game = self.game.clone();
        let listener = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            if let (Some(game), Some((json, bytes))) = (game.upgrade(), read_game(&event.data())) {
                tell(&game, Told::Said(Speaker::Game, json, bytes));
            }
        });
        own.set_onmessage(Some(listener.as_ref().unchecked_ref()));
        self.port.replace(Some(Port {
            port: own,
            _listener: listener,
        }));
        Ok(channel.port2())
    }
}

fn to_page(message: ToPage) -> Parcel {
    Parcel::new(About::ToPage, message.write().0)
}

/// Hands a message about the connection to a game, through its port.
fn pass(port: &MessagePort, parcel: Parcel) -> Result<(), JsValue> {
    let (message, transferred) = write_game(&parcel.json, parcel.bytes)?;
    port.post_message_with_transferable(&message, &transferred)
}
