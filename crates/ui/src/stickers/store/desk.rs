use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::api::{Answer, Api, Failure};
use veyvox_client::time::sleep;
use veyvox_domain::stickers::{PackId, PackStatus};
use veyvox_protocol::stickers::{Review, StorePack};

use crate::{
    account::{use_api, use_view},
    layers::{Layers, use_layers},
    tasks::Keeper,
    texts::{Texts, use_texts},
};

/// Somebody who still writes is not done yet.
const PAUSE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Explore,
    /// Those one made.
    Created,
    /// Those that wait for an admin.
    Reviews,
}

/// What somebody works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Edited {
    New,
    Pack(PackId),
}

/// Where a pack is on its way: with the version that is worked on, if there is one.
pub(super) fn stage(pack: &StorePack) -> PackStatus {
    pack.editing
        .as_ref()
        .map_or(pack.status, |editing| editing.editing_status)
}

/// What the store shows, and what is done there.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct StoreDesk {
    api: Signal<Option<Api>>,
    texts: Texts,
    keeper: Keeper,
    layers: Layers,
    is_admin: Signal<bool>,
    onchange: Callback<()>,
    pub(super) tab: Signal<Tab>,
    pub(super) words: Signal<String>,
    /// `None` until the server answers.
    pub(super) packs: Signal<Option<Vec<StorePack>>>,
    pub(super) created: Signal<Option<Vec<StorePack>>>,
    pub(super) reviews: Signal<Option<Vec<StorePack>>>,
    pub(super) problem: Signal<String>,
    /// The key of what went well.
    pub(super) done: Signal<Option<&'static str>>,
    /// The pack the server is asked to do something with.
    busy: Signal<Option<PackId>>,
    pub(super) previewed: Signal<Option<StorePack>>,
    pub(super) rejecting: Signal<Option<StorePack>>,
    pub(super) deleting: Signal<Option<StorePack>>,
    pub(super) edited: Signal<Option<Edited>>,
    /// An answer to something nobody asks any more is not shown.
    turn: Signal<u64>,
}

pub(super) fn use_store_desk(onchange: Callback<()>) -> StoreDesk {
    let api = use_api();
    let texts = use_texts();
    let layers = use_layers();
    let is_admin = use_view(|world| world.me().is_admin).unwrap_or_default();
    let desk = use_hook(|| StoreDesk {
        api,
        texts,
        keeper: Keeper::here(),
        layers,
        is_admin: Signal::new(is_admin),
        onchange,
        tab: Signal::new(Tab::Explore),
        words: Signal::new(String::new()),
        packs: Signal::new(None),
        created: Signal::new(None),
        reviews: Signal::new(None),
        problem: Signal::new(String::new()),
        done: Signal::new(None),
        busy: Signal::new(None),
        previewed: Signal::new(None),
        rejecting: Signal::new(None),
        deleting: Signal::new(None),
        edited: Signal::new(None),
        turn: Signal::new(0),
    });
    use_hook(move || {
        desk.load();
        if is_admin {
            desk.count_reviews();
        }
    });
    desk
}

impl StoreDesk {
    pub(super) fn is_admin(self) -> bool {
        (self.is_admin)()
    }

    pub(super) fn is_busy_with(self, id: &PackId) -> bool {
        self.busy.read().as_ref() == Some(id)
    }

    fn api(self) -> Option<Api> {
        self.api.peek().clone()
    }

    fn fail(mut self, failure: &Failure) {
        self.problem.set(self.texts.failure(failure));
    }

    fn begin(mut self) {
        self.problem.set(String::new());
        self.done.set(None);
    }

    /// Asks for what the open tab shows.
    pub(super) fn load(self) {
        self.begin();
        match *self.tab.peek() {
            Tab::Explore => self.load_with(self.packs, Duration::ZERO, async |api, words| {
                api.browse_packs(&words).await
            }),
            Tab::Created => self.load_created(),
            Tab::Reviews => self.load_with(self.reviews, Duration::ZERO, async |api, _| {
                api.packs_to_review().await
            }),
        }
    }

    fn load_created(self) {
        self.load_with(self.created, Duration::ZERO, async |api, _| {
            api.created_packs().await
        });
    }

    /// Looks for packs with other words.
    pub(super) fn search(mut self, words: String) {
        self.words.set(words);
        self.begin();
        self.load_with(self.packs, PAUSE, async |api, words| {
            api.browse_packs(&words).await
        });
    }

    fn load_with(
        mut self,
        mut to: Signal<Option<Vec<StorePack>>>,
        pause: Duration,
        ask: impl AsyncFnOnce(Api, String) -> Answer<Vec<StorePack>> + 'static,
    ) {
        let Some(api) = self.api() else {
            return;
        };
        let mine = *self.turn.peek() + 1;
        self.turn.set(mine);
        to.set(None);
        self.keeper.spawn(async move {
            sleep(pause).await;
            if *self.turn.peek() != mine {
                return;
            }
            let words = self.words.peek().clone();
            let answer = ask(api, words).await;
            if *self.turn.peek() != mine {
                return;
            }
            match answer {
                Ok(packs) => to.set(Some(packs)),
                Err(failure) => {
                    to.set(Some(Vec::new()));
                    self.fail(&failure);
                }
            }
        });
    }

    /// The number is on the tab before somebody opens it.
    fn count_reviews(mut self) {
        let Some(api) = self.api() else {
            return;
        };
        self.keeper.spawn(async move {
            // Without an answer there is no number.
            if let Ok(packs) = api.packs_to_review().await {
                self.reviews.set(Some(packs));
            }
        });
    }

    /// Has a pack at hand, or no longer.
    pub(super) fn install(mut self, pack: &StorePack) {
        let Some(api) = self.api() else {
            return;
        };
        let (id, is_wanted) = (pack.id.clone(), pack.is_installed != Some(true));
        self.keeper.spawn(async move {
            if let Err(failure) = api.install_pack(&id, is_wanted).await {
                self.fail(&failure);
                return;
            }
            for pack in self.packs.write().iter_mut().flatten() {
                if pack.id == id {
                    pack.is_installed = Some(is_wanted);
                }
            }
            self.change_preview(&id, |pack| pack.is_installed = Some(is_wanted));
            self.onchange.call(());
        });
    }

    fn change_preview(mut self, id: &PackId, change: impl FnOnce(&mut StorePack)) {
        if let Some(pack) = &mut *self.previewed.write()
            && pack.id == *id
        {
            change(pack);
        }
    }

    /// Shows what is in a pack.
    pub(super) fn preview(mut self, id: PackId) {
        let Some(api) = self.api() else {
            return;
        };
        self.keeper.spawn(async move {
            match api.store_pack(&id).await {
                Ok(pack) => self.previewed.set(Some(pack)),
                Err(failure) => self.fail(&failure),
            }
        });
    }

    /// The same with the version that is worked on, for whoever made it and for admins.
    pub(super) fn preview_draft(mut self, id: PackId) {
        let Some(api) = self.api() else {
            return;
        };
        self.keeper.spawn(async move {
            match api.pack_to_edit(&id).await {
                Ok(pack) => {
                    let status = stage(&pack);
                    self.previewed.set(Some(StorePack { status, ..pack }));
                }
                Err(failure) => self.fail(&failure),
            }
        });
    }

    /// Begins another version of a pack that is out there.
    pub(super) fn start_version(mut self, id: PackId) {
        let Some(api) = self.api() else {
            return;
        };
        self.keeper.spawn(async move {
            match api.start_pack_version(&id).await {
                Ok(_) => self.edited.set(Some(Edited::Pack(id))),
                Err(failure) => self.fail(&failure),
            }
        });
    }

    /// What was changed there is not known here.
    pub(super) fn leave_editor(mut self) {
        self.edited.set(None);
        self.begin();
        self.load_created();
        if self.is_admin() {
            self.count_reviews();
        }
    }

    pub(super) fn delete(mut self, id: PackId) {
        let Some(api) = self.api() else {
            return;
        };
        self.busy.set(Some(id.clone()));
        self.keeper.spawn(async move {
            let answer = api.delete_pack(&id).await;
            self.busy.set(None);
            self.deleting.set(None);
            match answer {
                Ok(()) => {
                    self.begin();
                    self.load_created();
                    self.onchange.call(());
                }
                Err(failure) => self.fail(&failure),
            }
        });
    }

    /// Lets everybody have a pack.
    pub(super) fn approve(self, id: PackId) {
        self.decide(id, "chat:stickers.approvedSuccess", async |api, id| {
            api.approve_pack(&id).await.map(|answer| answer.status)
        });
    }

    /// Sends a pack back. Whoever made it reads why.
    pub(super) fn reject(self, id: PackId, why: &str) {
        let why = Some(why.trim().to_owned()).filter(|why| !why.is_empty());
        self.decide(id, "chat:stickers.rejectedSuccess", async move |api, id| {
            let answer = api.reject_pack(&id, why.as_deref()).await;
            answer.map(|answer| answer.status)
        });
    }

    fn decide(
        mut self,
        id: PackId,
        done: &'static str,
        ask: impl AsyncFnOnce(Api, PackId) -> Answer<PackStatus> + 'static,
    ) {
        let Some(api) = self.api().filter(|_| self.busy.peek().is_none()) else {
            return;
        };
        self.busy.set(Some(id.clone()));
        self.begin();
        self.keeper.spawn(async move {
            let answer = ask(api, id.clone()).await;
            self.busy.set(None);
            self.rejecting.set(None);
            match answer {
                Ok(status) => {
                    self.done.set(Some(done));
                    if let Some(reviews) = &mut *self.reviews.write() {
                        reviews.retain(|pack| pack.id != id);
                    }
                    self.change_preview(&id, |pack| pack.status = status);
                    self.layers.give_focus_back();
                    self.onchange.call(());
                }
                Err(failure) => self.fail(&failure),
            }
        });
    }
}

/// What an admin said when they sent a pack back.
pub(super) fn objection(pack: &StorePack) -> Option<&str> {
    let Review { notes, .. } = pack.review.as_ref()?;
    notes
        .as_deref()
        .filter(|notes| !notes.is_empty() && stage(pack) == PackStatus::Rejected)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn pack(status: &str, editing: Option<&str>, notes: Option<&str>) -> StorePack {
        let mut pack = json!({
            "id": "a", "name": "Cats", "description": null, "creatorId": null, "creatorName": null,
            "coverAssetId": null, "coverUrl": null, "currentVersion": 1, "status": status,
            "itemCount": 3, "createdAt": 1, "updatedAt": 2,
            "reviewNotes": notes, "reviewedBy": null, "reviewedAt": null,
        });
        if let Some(editing) = editing {
            pack["editingVersion"] = 2.into();
            pack["editingStatus"] = editing.into();
        }
        serde_json::from_value(pack).unwrap()
    }

    #[test]
    fn a_pack_is_where_the_version_is_that_is_worked_on() {
        assert_eq!(stage(&pack("approved", None, None)), PackStatus::Approved);
        let next = pack("approved", Some("pending_review"), None);
        assert_eq!(stage(&next), PackStatus::PendingReview);
    }

    #[test]
    fn an_objection_is_shown_until_the_pack_is_sent_again() {
        let rejected = pack("rejected", None, Some("too dark"));
        assert_eq!(objection(&rejected), Some("too dark"));

        let again = pack("approved", Some("pending_review"), Some("too dark"));
        assert_eq!(objection(&again), None);
        assert_eq!(objection(&pack("rejected", None, None)), None);
    }
}
