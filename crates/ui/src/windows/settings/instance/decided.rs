//! What admins decided about the server. Several pages show and change a part of it.

use dioxus::prelude::*;
use veyvox_client::{
    api::{Answer, Failure},
    world::World,
};
use veyvox_protocol::admin::{ChangeInstance, InstanceSettings};

use super::parts::NotYet;
use crate::{
    account::{Account, use_api, use_view},
    texts::use_texts,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Decided {
    settings: Signal<Option<InstanceSettings>>,
    failure: Signal<Option<Failure>>,
    account: Account,
}

impl Decided {
    pub(super) fn get(self) -> Option<InstanceSettings> {
        self.settings.read().clone()
    }

    pub(super) async fn load(mut self) {
        let Some(api) = self.account.peek().clone() else {
            return;
        };
        self.failure.set(None);
        match api.instance_settings().await {
            Ok(settings) => self.settings.set(Some(settings)),
            Err(failure) => self.failure.set(Some(failure)),
        }
    }

    /// Decides something else.
    pub(super) async fn change(mut self, change: ChangeInstance) -> Answer<InstanceSettings> {
        let Some(api) = self.account.peek().clone() else {
            return Err(Failure::Unreachable);
        };
        let settings = api.change_instance(&change).await?;
        self.settings.set(Some(settings.clone()));
        Ok(settings)
    }
}

/// Asks what was decided, and follows it.
pub(super) fn use_decided() -> Decided {
    let account = use_api();
    let settings = use_signal(|| None);
    let failure = use_signal(|| None);
    let mut decided = Decided {
        settings,
        failure,
        account,
    };
    use_future(move || decided.load());
    let told = use_view(World::space_creation_open).flatten();
    use_effect(use_reactive!(|told| {
        let mut settings = decided.settings.write();
        if let (Some(is_open), Some(settings)) = (told, &mut *settings) {
            settings.space_creation_open = is_open;
        }
    }));
    decided
}

/// Stands on a page until there is something to show.
#[component]
pub(super) fn Undecided(decided: Decided) -> Element {
    let texts = use_texts();
    let failure = decided.failure.read().clone();
    rsx! {
        NotYet {
            waiting: texts.get("common:states.loadingSettings"),
            failure,
            onretry: move |()| {
                spawn(decided.load());
            },
        }
    }
}
