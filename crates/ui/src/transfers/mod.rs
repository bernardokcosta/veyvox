//! Files on their way to the server and back. They go on whatever is on the screen, and the
//! next time the app is opened.

mod button;
mod progress;

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use dioxus::{core::Task, prelude::*};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use veyvox_client::{
    api::Failure,
    files::{
        Content, NotMoved, Outbound, Place, Step, Ticket, download, forget_download, give_up,
        upload,
    },
    time::{Instant, sleep},
    world::outbox::{Enclosed, UploadId},
};
use veyvox_domain::ids::ItemId;

pub(crate) use self::{button::TransfersButton, progress::Progress};
use crate::{
    desk::{Desk, use_desk},
    host::{Host, Prepared, now_ms, use_host},
    own::use_own,
    tasks::Keeper,
    texts::Texts,
};

const NAME: &str = "transfers";
/// As many are moved at the same time. The others wait.
const AT_ONCE: usize = 4;
/// Nobody sees more often how far something is.
const SAY_EVERY: Duration = Duration::from_millis(100);
/// Not every change is written down by itself.
const SAVE_AFTER: Duration = Duration::from_millis(300);

/// Where a file goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    ToServer,
    ToComputer,
}

/// How it goes with a file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum State {
    /// A photo or a film gets lighter before it leaves. How far it is, in percent, is known for a
    /// film.
    Preparing(Option<u8>),
    /// Others are first.
    Queued,
    Active,
    Paused,
    Done,
    Failed(Reason),
    /// Somebody thought better of it.
    Aborted,
}

/// Why a file is not where it should be.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Reason {
    /// The server said no, or nothing.
    Asked(Failure),
    /// The file on this computer cannot be used.
    Here,
    /// It failed when the app was open the last time.
    Before,
}

impl Reason {
    fn text(&self, way: Way, texts: Texts) -> String {
        match (self, way) {
            (Self::Asked(failure), _) => texts.failure(failure),
            (Self::Here, Way::ToServer) => texts.get("uploads:failure.fileUnavailable"),
            (Self::Here, Way::ToComputer) => texts.get("uploads:failure.permissionDenied"),
            (Self::Before, Way::ToServer) => texts.get("uploads:failure.uploadError"),
            (Self::Before, Way::ToComputer) => texts.get("uploads:failure.downloadError"),
        }
    }
}

impl State {
    /// It moves, or will without anybody doing something.
    pub(crate) const fn is_on_its_way(&self) -> bool {
        matches!(self, Self::Preparing(_) | Self::Queued | Self::Active)
    }

    /// Nothing comes of it as it is.
    pub(crate) const fn is_lost(&self) -> bool {
        matches!(self, Self::Failed(_) | Self::Aborted)
    }
}

/// A file on its way, as it is shown.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Transfer {
    pub(crate) id: UploadId,
    pub(crate) way: Way,
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) moved: u64,
    pub(crate) state: State,
    /// The address of a small picture of it.
    pub(crate) preview: Option<String>,
}

impl Transfer {
    /// How much of it is there, up to 100.
    pub(crate) fn percent(&self) -> u64 {
        let whole = self.size.max(1);
        (self.moved.min(whole) * 100 + whole / 2) / whole
    }
}

/// What has to be done with a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Job {
    #[serde(rename_all = "camelCase")]
    Upload {
        path: Place,
        ticket: Option<Ticket>,
        /// What the server calls it, once it is there.
        item: Option<ItemId>,
        /// It was looked at already.
        is_ready: bool,
        may_shrink: bool,
    },
    #[serde(rename_all = "camelCase")]
    Download {
        from: String,
        to: Place,
        /// It is somebody else's, who does not learn who asks.
        is_outside: bool,
    },
}

impl Job {
    const fn way(&self) -> Way {
        match self {
            Self::Upload { .. } => Way::ToServer,
            Self::Download { .. } => Way::ToComputer,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    shown: Transfer,
    job: Job,
}

impl Entry {
    fn new(name: String, size: u64, job: Job) -> Self {
        let state = match job {
            Job::Upload { .. } => State::Preparing(None),
            Job::Download { .. } => State::Queued,
        };
        let shown = Transfer {
            id: UploadId::random(),
            way: job.way(),
            name,
            size,
            moved: 0,
            state,
            preview: None,
        };
        Self { shown, job }
    }

    fn outbound(&self) -> Option<Outbound> {
        let Job::Upload { path, .. } = &self.job else {
            return None;
        };
        Some(Outbound {
            name: self.shown.name.clone(),
            size: self.shown.size,
            content: Content::File(path.clone()),
        })
    }

    fn ticket(&mut self) -> Option<&mut Option<Ticket>> {
        match &mut self.job {
            Job::Upload { ticket, .. } => Some(ticket),
            Job::Download { .. } => None,
        }
    }
}

/// How it goes on with a file the next time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Rest {
    GoesOn,
    Paused,
    Done,
    Failed,
}

/// A file on its way, as it is written down.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    id: UploadId,
    name: String,
    size: u64,
    rest: Rest,
    preview: Option<String>,
    job: Job,
}

impl Kept {
    /// `None` for what nobody wants any more.
    fn of(entry: &Entry) -> Option<Self> {
        let shown = &entry.shown;
        let rest = match shown.state {
            State::Preparing(_) | State::Queued | State::Active => Rest::GoesOn,
            State::Paused => Rest::Paused,
            // It only matters for a message that is still being written.
            State::Done if shown.way == Way::ToServer => Rest::Done,
            State::Failed(_) => Rest::Failed,
            State::Done | State::Aborted => return None,
        };
        Some(Self {
            id: shown.id,
            name: shown.name.clone(),
            size: shown.size,
            rest,
            preview: shown.preview.clone(),
            job: entry.job.clone(),
        })
    }

    fn entry(self) -> Entry {
        let state = match (self.rest, &self.job) {
            (Rest::GoesOn, Job::Upload { is_ready, .. }) if !is_ready => State::Preparing(None),
            (Rest::GoesOn, _) => State::Queued,
            (Rest::Paused, _) => State::Paused,
            (Rest::Done, _) => State::Done,
            (Rest::Failed, _) => State::Failed(Reason::Before),
        };
        let shown = Transfer {
            id: self.id,
            way: self.job.way(),
            name: self.name,
            size: self.size,
            moved: if state == State::Done { self.size } else { 0 },
            state,
            preview: self.preview,
        };
        Entry {
            shown,
            job: self.job,
        }
    }
}

/// Every file that is on its way, or was a moment ago.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Transfers {
    entries: Signal<Vec<Entry>>,
    tasks: Signal<BTreeMap<UploadId, Task>>,
    turns: Signal<Arc<Semaphore>>,
    desk: Desk,
    host: Signal<Rc<dyn Host>>,
    /// Whoever signs out sends nothing any more.
    keeper: Keeper,
}

impl Transfers {
    /// All of them, oldest first.
    pub(crate) fn all(self) -> Vec<Transfer> {
        let entries = self.entries.read();
        entries.iter().map(|entry| entry.shown.clone()).collect()
    }

    pub(crate) fn read(self, id: UploadId) -> Option<Transfer> {
        let entries = self.entries.read();
        let entry = entries.iter().find(|entry| entry.shown.id == id)?;
        Some(entry.shown.clone())
    }

    /// Whether it is still on the list.
    pub(crate) fn is_there(self, id: UploadId) -> bool {
        self.peek(id).is_some()
    }

    /// A file for a message, or `None` if it does not get there as it is.
    pub(crate) fn enclosed(self, id: UploadId) -> Option<Enclosed> {
        let entry = self.peek(id).filter(|entry| !entry.shown.state.is_lost())?;
        let item = match entry.job {
            Job::Upload { item, .. } => item,
            Job::Download { .. } => return None,
        };
        Some(Enclosed { upload: id, item })
    }

    /// The files that are with the server, and what it calls them.
    pub(crate) fn there(self) -> Vec<(UploadId, ItemId)> {
        let entries = self.entries.peek();
        let there = entries.iter().filter_map(|entry| match entry.job {
            Job::Upload { item, .. } => Some((entry.shown.id, item?)),
            Job::Download { .. } => None,
        });
        there.collect()
    }

    /// Sends a file to the server, for a message.
    pub(crate) fn send(self, file: Outbound) -> Option<UploadId> {
        let Content::File(path) = file.content else {
            tracing::error!("a file without a place cannot be sent");
            return None;
        };
        let job = Job::Upload {
            path,
            ticket: None,
            item: None,
            is_ready: false,
            may_shrink: true,
        };
        Some(self.start(Entry::new(file.name, file.size, job)))
    }

    /// Lets somebody choose where to save what is at this address, and gets it.
    pub(crate) fn save(self, address: String, name: String, size: u64) {
        let place = self.host.peek().choose_place(&name);
        self.spawn(async move {
            let Some(to) = place.await else {
                return;
            };
            let name = to.name().unwrap_or(name);
            let is_outside = !address.starts_with('/');
            let from = address;
            let job = Job::Download {
                from,
                to,
                is_outside,
            };
            self.start(Entry::new(name, size, job));
        });
    }

    pub(crate) fn pause(self, id: UploadId) {
        self.stop(id);
        self.change(id, |entry| entry.shown.state = State::Paused);
    }

    /// Goes on, or tries again.
    pub(crate) fn resume(self, id: UploadId) {
        self.stop(id);
        self.change(id, |entry| {
            let is_ready = !matches!(
                entry.job,
                Job::Upload {
                    is_ready: false,
                    ..
                }
            );
            entry.shown.state = if is_ready {
                State::Queued
            } else {
                State::Preparing(None)
            };
        });
        self.run(id);
    }

    /// Sends a photo or a film as it is.
    pub(crate) fn send_original(self, id: UploadId) {
        self.change(id, |entry| {
            if let Job::Upload { may_shrink, .. } = &mut entry.job {
                *may_shrink = false;
            }
        });
        self.resume(id);
    }

    /// Leaves it, and what is there of it.
    pub(crate) fn abort(self, id: UploadId) {
        self.stop(id);
        let Some(entry) = self.peek(id) else {
            return;
        };
        if entry.shown.state == State::Done {
            return;
        }
        self.change(id, |entry| entry.shown.state = State::Aborted);
        self.forget(&entry);
        match entry.job {
            Job::Upload {
                ticket: Some(ticket),
                ..
            } => {
                let api = self.desk.account.peek().clone();
                self.spawn(async move {
                    if let Some(api) = api
                        && let Err(error) = give_up(&api, &ticket).await
                    {
                        tracing::debug!(%error, "the server was not told");
                    }
                });
            }
            Job::Upload { .. } => {}
            Job::Download { to, .. } => {
                self.spawn(async move { forget_download(&to).await });
            }
        }
    }

    /// Takes it off the list, and stops it if it has to.
    pub(crate) fn remove(mut self, id: UploadId) {
        self.abort(id);
        self.entries.write().retain(|entry| entry.shown.id != id);
    }

    /// Work that goes on until nobody is signed in any more.
    pub(crate) fn spawn(self, work: impl Future<Output = ()> + 'static) -> Task {
        self.keeper.spawn(work)
    }

    fn peek(self, id: UploadId) -> Option<Entry> {
        let entries = self.entries.peek();
        entries.iter().find(|entry| entry.shown.id == id).cloned()
    }

    fn change(mut self, id: UploadId, change: impl FnOnce(&mut Entry)) {
        let mut entries = self.entries.write();
        if let Some(entry) = entries.iter_mut().find(|entry| entry.shown.id == id) {
            change(entry);
        }
    }

    fn forget(self, entry: &Entry) {
        if let Some(file) = entry.outbound() {
            self.host.peek().forget_file(&file);
        }
    }

    fn stop(mut self, id: UploadId) {
        let task = self.tasks.write().remove(&id);
        if let Some(task) = task {
            task.cancel();
        }
    }

    fn start(mut self, entry: Entry) -> UploadId {
        let id = entry.shown.id;
        self.entries.write().push(entry);
        self.run(id);
        id
    }

    /// Goes on with a file until it is there or cannot get there.
    fn run(mut self, id: UploadId) {
        let task = self.spawn(async move {
            let done = self.moved(id).await;
            let state = match done {
                Ok(()) => State::Done,
                Err(NotMoved::Asked(failure)) => State::Failed(Reason::Asked(failure)),
                Err(NotMoved::Here(error)) => {
                    tracing::warn!(%error, "a file on this computer cannot be used");
                    State::Failed(Reason::Here)
                }
            };
            self.tasks.write().remove(&id);
            self.change(id, |entry| {
                if state == State::Done {
                    entry.shown.moved = entry.shown.size;
                }
                entry.shown.state = state;
            });
        });
        self.tasks.write().insert(id, task);
    }

    async fn moved(self, id: UploadId) -> Result<(), NotMoved> {
        self.prepare(id).await?;
        let turns = Arc::clone(&self.turns.peek());
        // Nobody closes it.
        let _turn = turns.acquire().await.map_err(std::io::Error::other)?;
        self.change(id, |entry| entry.shown.state = State::Active);
        let Some(entry) = self.peek(id) else {
            return Ok(());
        };

        let mut said_at = None::<Instant>;
        let mut say = move |moved: u64, is_end: bool| {
            if is_end || said_at.is_none_or(|at| at.elapsed() >= SAY_EVERY) {
                said_at = Some(Instant::now());
                self.change(id, |entry| entry.shown.moved = moved);
            }
        };
        let Some(api) = self.desk.account.peek().clone() else {
            return Err(Failure::Unreachable.into());
        };
        match &entry.job {
            Job::Upload { ticket, .. } => {
                let Some(file) = entry.outbound() else {
                    return Ok(());
                };
                let hear = |step| match step {
                    Step::Known(new) => self.change(id, |entry| {
                        if let Some(ticket) = entry.ticket() {
                            *ticket = Some(new);
                        }
                    }),
                    Step::Moved(moved) => say(moved, moved == file.size),
                };
                let there = upload(&api, &file, ticket.clone(), now_ms(), hear).await?;
                self.change(id, |entry| {
                    if let Job::Upload { item, .. } = &mut entry.job {
                        *item = Some(there.id);
                    }
                });
                self.forget(&entry);
                self.desk.change(|world| world.uploaded(id, there.id));
            }
            Job::Download {
                from,
                to,
                is_outside,
            } => {
                let (http, from) = if *is_outside {
                    let from = from.parse().map_err(|_| Failure::Unreadable)?;
                    (self.host.peek().outside_http(), from)
                } else {
                    (self.host.peek().http(), api.origin().at(from))
                };
                let hear = |moved, whole: Option<u64>| {
                    if let Some(whole) = whole {
                        let known = self.peek(id).map(|entry| entry.shown.size);
                        if known != Some(whole) {
                            self.change(id, |entry| entry.shown.size = whole);
                        }
                    }
                    say(moved, whole == Some(moved));
                };
                download(&http, from, to, true, hear).await?;
                let is_there = self.host.peek().deliver(to).await;
                if !is_there {
                    let error = std::io::Error::other("the system does not take it");
                    return Err(NotMoved::Here(error));
                }
            }
        }
        Ok(())
    }

    /// Looks at a file for a message, unless that was done before.
    async fn prepare(self, id: UploadId) -> Result<(), NotMoved> {
        let Some(entry) = self.peek(id) else {
            return Ok(());
        };
        let Job::Upload {
            is_ready: false,
            may_shrink,
            ..
        } = entry.job
        else {
            return Ok(());
        };
        let Some(file) = entry.outbound() else {
            return Ok(());
        };
        let percent = move |percent| {
            self.change(id, |entry| {
                entry.shown.state = State::Preparing(Some(percent));
            });
        };
        let host = self.host.peek().clone();
        let prepared = host.prepare(file, may_shrink, Rc::new(percent));
        let Some(Prepared { file, preview }) = prepared.await else {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
        };
        let Content::File(prepared) = file.content else {
            return Err(std::io::Error::from(std::io::ErrorKind::Unsupported).into());
        };
        self.change(id, |entry| {
            if let Job::Upload { path, is_ready, .. } = &mut entry.job {
                *path = prepared;
                *is_ready = true;
            }
            entry.shown.name = file.name;
            entry.shown.size = file.size;
            entry.shown.preview = preview;
            entry.shown.state = State::Queued;
        });
        Ok(())
    }
}

/// Goes on with the files of this account, for everything below. `needed` are those that a
/// message waits for which is still being written.
pub(crate) fn use_kept_transfers(needed: impl FnOnce() -> BTreeSet<UploadId>) -> Transfers {
    let own = use_own();
    let (desk, host) = (use_desk(), use_host());
    let transfers = use_context_provider({
        let own = own.clone();
        move || {
            let needed = needed();
            let kept: Vec<Kept> = own.load(NAME).unwrap_or_default();
            let kept = kept
                .into_iter()
                .filter(|kept| kept.rest != Rest::Done || needed.contains(&kept.id));
            Transfers {
                entries: Signal::new(kept.map(Kept::entry).collect()),
                tasks: Signal::new(BTreeMap::new()),
                turns: Signal::new(Arc::new(Semaphore::new(AT_ONCE))),
                desk,
                host: Signal::new(host),
                keeper: Keeper::here(),
            }
        }
    });
    use_hook(move || {
        for transfer in transfers.all() {
            if transfer.state.is_on_its_way() {
                transfers.run(transfer.id);
            }
        }
    });
    let kept = use_memo(move || {
        let entries = transfers.entries.read();
        entries.iter().filter_map(Kept::of).collect::<Vec<_>>()
    });
    use_resource(move || {
        let (own, kept) = (own.clone(), kept());
        async move {
            sleep(SAVE_AFTER).await;
            own.save(NAME, &kept);
        }
    });
    transfers
}

pub(crate) fn use_transfers() -> Transfers {
    use_context()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn sent(state: State, is_ready: bool) -> Entry {
        let job = Job::Upload {
            path: "a.png".into(),
            ticket: None,
            item: None,
            is_ready,
            may_shrink: true,
        };
        let mut entry = Entry::new("a.png".to_owned(), 10, job);
        entry.shown.moved = 5;
        entry.shown.state = state;
        entry
    }

    /// Written down and read again.
    fn next_time(entry: &Entry) -> Option<State> {
        let written = serde_json::to_string(&Kept::of(entry)?).unwrap();
        let kept: Kept = serde_json::from_str(&written).unwrap();
        assert_eq!(kept.id, entry.shown.id);
        Some(kept.entry().shown.state)
    }

    #[rstest]
    #[case(State::Active, true, Some(State::Queued))]
    #[case(State::Queued, true, Some(State::Queued))]
    #[case(State::Preparing(Some(40)), false, Some(State::Preparing(None)))]
    #[case(State::Paused, true, Some(State::Paused))]
    #[case(State::Done, true, Some(State::Done))]
    #[case(State::Failed(Reason::Here), true, Some(State::Failed(Reason::Before)))]
    #[case(State::Aborted, true, None)]
    fn a_file_goes_on_next_time(
        #[case] state: State,
        #[case] is_ready: bool,
        #[case] next: Option<State>,
    ) {
        assert_eq!(next_time(&sent(state, is_ready)), next);
    }

    #[test]
    fn a_file_that_was_saved_is_forgotten() {
        let job = Job::Download {
            from: "/api/uploads/a.png".to_owned(),
            to: "a.png".into(),
            is_outside: false,
        };
        let mut entry = Entry::new("a.png".to_owned(), 10, job);
        entry.shown.state = State::Done;
        assert_eq!(next_time(&entry), None);
    }

    #[rstest]
    #[case(0, 10, 0)]
    #[case(5, 10, 50)]
    #[case(2, 3, 67)]
    #[case(10, 10, 100)]
    #[case(12, 10, 100)]
    #[case(0, 0, 0)]
    fn how_far_it_is(#[case] moved: u64, #[case] size: u64, #[case] percent: u64) {
        let mut entry = sent(State::Active, true);
        entry.shown.moved = moved;
        entry.shown.size = size;
        assert_eq!(entry.shown.percent(), percent);
    }
}
