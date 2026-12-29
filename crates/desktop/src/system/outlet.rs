//! What follows from something that somebody did outside of the window. From any thread.

use reqwest::Client;
use tokio::runtime::Handle;
use veyvox_client::api::Api;
use veyvox_domain::ids::ConversationId;
use veyvox_native::resources::Resources;
use veyvox_platform::{identity::SOURCE, links::Link, tray::Used};
use veyvox_ui::{Call, Goal, RELEASES};

use super::{Calls, menus::Chosen};
use crate::{
    computer::open_link,
    shell::{Order, Orders},
};

#[derive(Clone)]
pub(super) struct Outlet {
    pub(super) calls: Calls,
    pub(super) orders: Orders,
    pub(super) http: Client,
    pub(super) resources: Resources,
    /// The systems call from threads of their own.
    pub(super) runtime: Handle,
}

impl Outlet {
    /// Somebody used the icon beside the clock.
    pub(super) fn used(&self, used: Used<Chosen>) {
        match used {
            Used::Icon => self.orders.give(Order::ShowOrHide),
            Used::Item(chosen) => self.chosen(chosen),
        }
    }

    /// Somebody chose something from a menu.
    pub(super) fn chosen(&self, chosen: Chosen) {
        match chosen {
            Chosen::Show => self.orders.give(Order::Show),
            Chosen::Hide => self.orders.give(Order::Hide),
            Chosen::CheckForUpdate => self.orders.give(Order::CheckForUpdate),
            Chosen::InstallUpdate => self.orders.give(Order::InstallUpdate),
            Chosen::LoadUpdate => {
                let _inside = self.runtime.enter();
                open_link(RELEASES);
            }
            Chosen::ChooseServer => self.call(Call::ChooseServer),
            Chosen::SourceCode => self.show_source_code(),
            Chosen::Quit => self.orders.give(Order::Quit),
            #[cfg(target_os = "macos")]
            Chosen::Edit(edit) => self.orders.give(Order::Edit(edit)),
        }
    }

    /// Goes to something in the app, or only to the app.
    pub(super) fn open(&self, goal: Option<Goal>) {
        match goal {
            Some(goal) => self.call(Call::Open(goal)),
            None => self.orders.give(Order::Show),
        }
    }

    /// The app was started once more, with these.
    pub(super) fn started<'a>(&self, arguments: impl IntoIterator<Item = &'a str>) {
        self.open(Link::among(arguments).and_then(goal));
    }

    fn call(&self, call: Call) {
        self.orders.give(Order::Show);
        self.calls.tell(call);
    }

    /// The licence gives whoever uses a server the right to its source code, so the server
    /// says where that is.
    fn show_source_code(&self) {
        let (http, server) = (self.http.clone(), self.resources.server());
        self.runtime.spawn(async move {
            let info = match server {
                Some(server) => Api::new(http, server).instance_info().await.ok(),
                None => None,
            };
            let address = info.map(|info| info.source_code_url);
            open_link(address.as_deref().unwrap_or(SOURCE));
        });
    }
}

/// Where a link leads in the app.
pub(super) fn goal(link: Link) -> Option<Goal> {
    match link {
        Link::Join(invite) => Some(Goal::Invitation(invite)),
        Link::Channel(id) => {
            let id = id.parse().ok()?;
            Some(Goal::Conversation(ConversationId::new(id)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal_of(link: &str) -> Option<Goal> {
        Link::read(link).and_then(goal)
    }

    #[test]
    fn links_lead_to_invites_and_conversations() {
        let invitation = Goal::Invitation("abc".to_owned());
        assert_eq!(goal_of("veyvox://join/abc"), Some(invitation));
        let conversation = Goal::Conversation(ConversationId::new(12));
        assert_eq!(goal_of("veyvox://channel/@me/12"), Some(conversation));
        assert_eq!(goal_of("veyvox://channel/1/99999999999999999999999"), None);
    }
}
