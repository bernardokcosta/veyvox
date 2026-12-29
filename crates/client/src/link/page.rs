//! Sockets of a browser.

use std::{
    future::{Ready, ready},
    io,
    rc::Rc,
};

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use web_sys::{CloseEvent, MessageEvent, WebSocket};

use crate::Origin;

/// What asks the server. The browser does the rest.
///
/// # Errors
///
/// Never. It is as on a computer, where the system can refuse it.
pub fn http_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder().build()
}

/// What happens to a socket.
enum Frame {
    Opened,
    Text(String),
    Closed,
}

/// An open socket. It is closed when this is dropped.
pub(super) struct Stream {
    socket: WebSocket,
    /// The server says a lot, and is the one that stops if nobody listens.
    frames: UnboundedReceiver<Frame>,
    _listeners: Listeners,
}

/// They have to live as long as the socket.
struct Listeners {
    _open: Closure<dyn FnMut()>,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _close: Closure<dyn FnMut(CloseEvent)>,
}

impl Stream {
    /// Opens a socket to `/ws`.
    pub(super) async fn open(_http: reqwest::Client, origin: Origin) -> io::Result<Self> {
        let mut address = origin.at("/ws");
        let scheme = if origin.is_plain() { "ws" } else { "wss" };
        address
            .set_scheme(scheme)
            .map_err(|()| io::Error::other("no address for a socket"))?;
        let socket = WebSocket::new(address.as_str()).map_err(|error| refused(&error))?;

        let (tell, frames) = unbounded_channel();
        let tell = Rc::new(tell);
        let own = Rc::clone(&tell);
        // Nobody listens any more once this is dropped, and then nothing has to be said.
        let open = Closure::<dyn FnMut()>::new(move || {
            let _ = own.send(Frame::Opened);
        });
        let own = Rc::clone(&tell);
        let message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            if let Some(text) = event.data().as_string() {
                let _ = own.send(Frame::Text(text));
            }
        });
        let close = Closure::<dyn FnMut(CloseEvent)>::new(move |event: CloseEvent| {
            tracing::info!(code = event.code(), "the connection closed");
            let _ = tell.send(Frame::Closed);
        });
        socket.set_onopen(Some(open.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(message.as_ref().unchecked_ref()));
        socket.set_onclose(Some(close.as_ref().unchecked_ref()));

        let mut stream = Self {
            socket,
            frames,
            _listeners: Listeners {
                _open: open,
                _message: message,
                _close: close,
            },
        };
        match stream.frames.recv().await {
            Some(Frame::Opened) => Ok(stream),
            _ => Err(io::ErrorKind::ConnectionRefused.into()),
        }
    }

    /// The next text. `None` once it is closed. Nothing is lost if it is not waited for to
    /// the end.
    pub(super) async fn next(&mut self) -> Option<String> {
        loop {
            match self.frames.recv().await? {
                Frame::Text(text) => return Some(text),
                Frame::Closed => return None,
                Frame::Opened => {}
            }
        }
    }

    /// Whether it was taken. On a computer that takes a while.
    #[expect(clippy::needless_pass_by_value, reason = "a computer keeps it")]
    pub(super) fn send(&mut self, text: String) -> Ready<bool> {
        let is_open = self.socket.ready_state() == WebSocket::OPEN;
        ready(is_open && self.socket.send_with_str(&text).is_ok())
    }

    #[expect(clippy::unused_async, reason = "on a computer it takes a while")]
    pub(super) async fn close(&mut self) {
        let _ = self.socket.close();
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.socket.set_onopen(None);
        self.socket.set_onmessage(None);
        self.socket.set_onclose(None);
        let _ = self.socket.close();
    }
}

fn refused(error: &JsValue) -> io::Error {
    io::Error::other(format!("{error:?}"))
}
