//! What this client gets of the others.

use std::time::Duration;

use serde_json::Value;
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::{MediaRequest, Source};

use super::{About, Media, MediaAction, Timer};
use crate::engine::LinkOrder;

const WATCH_RETRY: Duration = Duration::from_secs(2);
const WATCH_ATTEMPTS: u8 = 3;

impl Media {
    /// Asks for something somebody sends, now or once they send it. The size is how large
    /// it is drawn, in device pixels on the longer side; `None` for not at all.
    pub fn watch(&mut self, user_id: UserId, source: Source, size: Option<u32>, now: Duration) {
        let key = (user_id, source);
        if self.watched.get(&key).copied() == size {
            return;
        }
        match size {
            Some(size) => self.watched.insert(key, size),
            None => self.watched.remove(&key),
        };
        let tracks = self
            .remote
            .iter()
            .filter(|(_, it)| (it.track.user_id, it.track.source) == key)
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for track in tracks {
            self.update_watch(&track, 1, now);
        }
    }

    /// Asks the server for a track, for another size of it, or not to send it any more.
    pub(super) fn update_watch(&mut self, id: &str, attempt: u8, now: Duration) {
        let (Some(connections), Some(remote)) = (&mut self.connections, self.remote.get_mut(id))
        else {
            return;
        };
        if !connections.is_listening || remote.track.source == Source::Microphone {
            return;
        }
        let key = (remote.track.user_id, remote.track.source);
        let size = self.watched.get(&key).copied();
        let before = connections.watching.get(id).copied();
        if size == before {
            return;
        }

        let track = id.to_owned();
        let Some(size) = size else {
            connections.watching.remove(id);
            remote.is_here = false;
            self.order(LinkOrder::Forget {
                track: track.clone(),
            });
            self.actions.push_back(MediaAction::TracksChanged);
            self.ask(MediaRequest::Unwatch { track }, About::Nothing, now);
            return;
        };
        connections.watching.insert(track.clone(), size);
        let about = About::Watch {
            track: track.clone(),
            size,
            before,
            attempt,
        };
        self.ask(MediaRequest::Watch { track, size }, about, now);
    }

    pub(super) fn not_watched(
        &mut self,
        track: String,
        size: u32,
        before: Option<u32>,
        attempt: u8,
        now: Duration,
    ) {
        let Some(connections) = &mut self.connections else {
            return;
        };
        if connections.watching.get(&track) != Some(&size) {
            return;
        }
        match before {
            Some(before) => connections.watching.insert(track.clone(), before),
            None => connections.watching.remove(&track),
        };
        if attempt < WATCH_ATTEMPTS {
            let attempt = attempt + 1;
            self.timers
                .set(now + WATCH_RETRY, Timer::WatchAgain { track, attempt });
        }
    }

    /// The server sends something from now on.
    pub(super) fn receive(&mut self, track: String, id: String, rtp_parameters: Value) {
        if let Some((user_id, source)) = self.expects(&track) {
            self.order(LinkOrder::Receive {
                track,
                user_id,
                source,
                id,
                rtp_parameters,
            });
        }
    }

    pub(super) fn received(&mut self, track: &str, now: Duration) {
        let Some((_, source)) = self.expects(track) else {
            return;
        };
        if let Some(remote) = self.remote.get_mut(track) {
            remote.is_here = true;
        }
        self.actions.push_back(MediaAction::TracksChanged);
        if !source.is_audio() {
            let track = track.to_owned();
            self.ask(MediaRequest::Drawing { track }, About::Nothing, now);
        }
    }

    pub(super) fn removed(&mut self, track: &str) {
        if self.own_removed(track) || self.remote.remove(track).is_none() {
            return;
        }
        if let Some(connections) = &mut self.connections {
            connections.watching.remove(track);
        }
        self.order(LinkOrder::Forget {
            track: track.to_owned(),
        });
        self.actions.push_back(MediaAction::TracksChanged);
    }

    /// Whose it is and what it is, if it should still arrive.
    fn expects(&self, track: &str) -> Option<(UserId, Source)> {
        let connections = self.connections.as_ref()?;
        let it = &self.remote.get(track)?.track;
        let is_wanted = it.source == Source::Microphone || connections.watching.contains_key(track);
        is_wanted.then_some((it.user_id, it.source))
    }
}
