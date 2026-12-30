//! What somebody who is signed in can do.

use dioxus::prelude::*;
use tokio::sync::mpsc::UnboundedSender;
use veyvox_client::{
    Token,
    api::{Answer, Api},
    link::Speaker,
    world::{Need, World},
};
use veyvox_protocol::ClientEvent;

use crate::{
    account::{Account, Known},
    host::now_ms,
    layout::Layout,
    parts::{Toasts, Tone},
    tasks::Keeper,
    texts::Texts,
};

/// What the session is asked for.
#[derive(Debug)]
pub(crate) enum Wish {
    /// To find out what is not known.
    Ask(Vec<Need>),
    /// To go on with another token: the one before does not work any more.
    Renew(Token),
    /// To end.
    SignOut,
}

/// Where everything starts that somebody does, so that no screen knows how it gets to the
/// server.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Desk {
    pub(crate) known: Known,
    pub(crate) account: Account,
    /// Goes to the session. It takes them at once, and each is one thing somebody did.
    pub(crate) wishes: Signal<Option<UnboundedSender<Wish>>>,
    pub(crate) speaker: Signal<Option<Speaker>>,
    pub(crate) toasts: Toasts,
    pub(crate) texts: Texts,
    keeper: Keeper,
}

impl Desk {
    pub(crate) fn new(known: Known, account: Account) -> Self {
        Self {
            known,
            account,
            wishes: Signal::new(None),
            speaker: Signal::new(None),
            toasts: consume_context(),
            texts: consume_context(),
            keeper: Keeper::here(),
        }
    }

    /// Changes what is known, and asks the server what follows from it.
    pub(crate) fn change(mut self, change: impl FnOnce(&mut World) -> Vec<Need>) {
        let needs = match &mut *self.known.write() {
            Some(world) => {
                world.set_time(now_ms());
                change(world)
            }
            None => return,
        };
        if needs.is_empty() {
            return;
        }
        self.wish(Wish::Ask(needs));
    }

    fn wish(self, wish: Wish) {
        if let Some(session) = &*self.wishes.peek() {
            // Without a session nobody is signed in any more.
            let _ = session.send(wish);
        }
    }

    /// Ends the session on this device.
    pub(crate) fn sign_out(self) {
        self.wish(Wish::SignOut);
    }

    /// Goes on with another token, which the server gave when the one before ended.
    pub(crate) fn renew(self, token: Token) {
        self.wish(Wish::Renew(token));
    }

    /// Changes what is known, and tells the server about it.
    pub(crate) fn tell(self, change: impl FnOnce(&mut World) -> Option<ClientEvent>) {
        let mut news = None;
        self.change(|world| {
            news = change(world);
            Vec::new()
        });
        if let Some(news) = news {
            self.say(news);
        }
    }

    /// Tells the server something it does not answer.
    pub(crate) fn say(self, event: ClientEvent) {
        if let Some(speaker) = &*self.speaker.peek() {
            // Without a connection it does not matter any more when there is one again.
            let _ = speaker.say(event);
        }
    }

    /// Work that goes on until nobody is signed in any more.
    pub(crate) fn spawn(self, work: impl Future<Output = ()> + 'static) {
        self.keeper.spawn(work);
    }

    /// Asks the server to do something, and says so if it does not. Goes on when whoever
    /// asked is no longer on the screen.
    pub(crate) fn request<Asked>(self, question: impl FnOnce(Api) -> Asked)
    where
        Asked: Future<Output = Answer<()>> + 'static,
    {
        let Some(api) = self.account.peek().clone() else {
            return;
        };
        let answer = question(api);
        self.spawn(async move {
            if let Err(failure) = answer.await {
                self.toasts.warn(self.texts.failure(&failure));
            }
        });
    }

    /// The same, and says when it is done, on a phone: there nothing else on the screen may
    /// show it.
    pub(crate) fn request_and_tell<Asked>(
        self,
        layout: Layout,
        done: &'static str,
        question: impl FnOnce(Api) -> Asked,
    ) where
        Asked: Future<Output = Answer<()>> + 'static,
    {
        self.request(move |api| {
            let answer = question(api);
            async move {
                answer.await?;
                if layout.is_pocket() {
                    self.toasts.show(Tone::Success, self.texts.get(done));
                }
                Ok(())
            }
        });
    }
}

/// What somebody who is signed in can do.
pub(crate) fn use_desk() -> Desk {
    use_context()
}
