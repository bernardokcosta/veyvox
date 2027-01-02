//! The screen this client shares.
//!
//! A share begins with a preview that nobody else sees. Only then it is sent, so that
//! somebody who changes their mind has shown nothing.

use std::time::Duration;

use veyvox_protocol::media::Source;

use super::{Action, Choice, Notice, Session, Turn};
use crate::{
    engine::{Codec, Counters, Problem, ScreenSetup},
    quality::{
        Governor, Load, ScreenChoice, ScreenMode, ScreenPlan, ShareLimit, screen_audio_outgoing,
        screen_outgoing, screen_plan, step_count, strain,
    },
};

const UPLINK_READ_EVERY: Duration = Duration::from_secs(1);

/// Whether what is heard on this computer is part of a share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SoundState {
    /// It is not wanted.
    #[default]
    Off,
    /// It is being captured.
    Starting,
    /// Others can hear it.
    On,
}

#[derive(Debug, Default)]
pub(super) struct Screen {
    turn: Turn,
    share: Option<Share>,
    /// While a game talks to the server, the share leaves it room on the upload.
    limit: Option<ShareLimit>,
    upload: Option<(Duration, u64)>,
    /// A game runs on this computer, and shares it with the encoder.
    is_beside_game: bool,
}

#[derive(Debug)]
struct Share {
    turn: u32,
    shown: Option<String>,
    size: Option<(u32, u32)>,
    /// Others can see it, or will as soon as there is a picture.
    is_started: bool,
    /// What was settled when it was sent: the codec and the number of sizes.
    sent: Option<(Codec, usize)>,
    /// Pictures per second it may have at most.
    framerate: Option<u32>,
    /// Somebody who watches cannot play H.265, so it is not used for this share any more.
    is_for_everybody: bool,
    sound: SoundState,
    governor: Governor,
    governor_read: Option<(Duration, Counters)>,
    /// What the steps of the governor are made of.
    choice: ScreenChoice,
    /// What the capture is asked for.
    setup: ScreenSetup,
}

impl Screen {
    pub(super) const fn is_shared(&self) -> bool {
        matches!(&self.share, Some(share) if share.is_started && share.sent.is_some())
    }

    pub(super) const fn sound(&self) -> SoundState {
        match &self.share {
            Some(share) => share.sound,
            None => SoundState::Off,
        }
    }

    pub(super) const fn size(&self) -> Option<(u32, u32)> {
        match &self.share {
            Some(share) => share.size,
            None => None,
        }
    }

    pub(super) fn setup(&self) -> Option<ScreenSetup> {
        self.share.as_ref().map(|share| share.setup.clone())
    }

    pub(super) fn off(&mut self) {
        self.share = None;
    }

    /// The engine ended, and opens it again.
    pub(super) fn closed(&mut self) {
        if let Some(share) = &mut self.share
            && share.sound == SoundState::On
        {
            share.sound = SoundState::Starting;
        }
    }

    pub(super) fn hold_back(&mut self, is_held: bool) {
        if is_held {
            self.limit.get_or_insert_default();
        } else {
            self.limit = None;
            self.upload = None;
        }
    }
}

impl Session {
    /// Shows this client how a screen or window would be shared. Nobody else sees it.
    /// `None` leaves the choice to the system.
    pub fn stage_screen(&mut self, shown: Option<String>, now: Duration) {
        if self.call.is_none() || self.screen.is_shared() {
            return;
        }
        let turn = self.screen.turn.next();
        let plan = screen_plan(self.settings.screen, &self.limits, None, 0, self.has_h265());
        let share = Share {
            turn,
            shown: shown.clone(),
            size: None,
            is_started: false,
            sent: None,
            framerate: None,
            is_for_everybody: false,
            sound: SoundState::Off,
            governor: Governor::default(),
            governor_read: None,
            choice: self.settings.screen,
            setup: ScreenSetup {
                turn,
                shown,
                capture: plan.capture,
                is_text: self.settings.screen.mode == ScreenMode::Text,
                is_sdr: self.settings.screen.force_sdr,
                has_sound: false,
            },
        };
        self.screen.share = Some(share);
        self.set_up();
        self.settle(now);
    }

    /// What is staged, if something is: which screen or window.
    #[must_use]
    pub fn staged_screen(&self) -> Option<&Option<String>> {
        let share = self.screen.share.as_ref();
        share.filter(|it| !it.is_started).map(|it| &it.shown)
    }

    /// Forgets what was staged.
    pub fn unstage_screen(&mut self, now: Duration) {
        if self.staged_screen().is_some() {
            self.screen.off();
            self.set_up();
        }
        self.settle(now);
    }

    /// Shows what is staged to the others.
    pub fn start_sharing(&mut self, now: Duration) {
        if self.call.is_none() {
            return;
        }
        let has_sound = self.settings.screen.share_audio;
        let Some(share) = &mut self.screen.share else {
            return;
        };
        share.is_started = true;
        if has_sound {
            share.sound = SoundState::Starting;
        }
        share.setup.has_sound = has_sound;
        self.set_up();
        self.send_screen();
        self.settle(now);
    }

    /// Whether a share is on its way that nobody can see yet: the system asks what it shall
    /// be, or the first picture is not there.
    #[must_use]
    pub const fn is_share_starting(&self) -> bool {
        matches!(&self.screen.share, Some(share) if share.is_started && share.sent.is_none())
    }

    /// Shares nothing any more, whoever ended it.
    pub fn stop_sharing(&mut self, now: Duration) {
        if self.screen.share.is_none() {
            return;
        }
        self.screen.off();
        if let Some(call) = &mut self.call {
            call.media.unpublish(Source::Screen, now);
            call.media.unpublish(Source::ScreenAudio, now);
            call.watchers.clear();
        }
        self.set_up();
        self.say_status();
        self.settle(now);
    }

    pub(super) fn screen_opened(&mut self, turn: u32, size: (u32, u32)) {
        let Some(share) = self.screen.share.as_mut().filter(|it| it.turn == turn) else {
            return;
        };
        if share.size != Some(size) {
            share.size = Some(size);
            self.send_screen();
        }
    }

    pub(super) fn screen_failed(&mut self, turn: u32, problem: Problem, now: Duration) {
        let Some(share) = self.screen.share.as_ref().filter(|it| it.turn == turn) else {
            return;
        };
        // Neither a shared window that was closed nor somebody who changed their mind failed.
        let is_end =
            problem == Problem::Cancelled || (share.size.is_some() && problem == Problem::Missing);
        if !is_end {
            self.notice(Notice::NoScreen(problem));
        }
        self.stop_sharing(now);
    }

    pub(super) fn sound_opened(&mut self, turn: u32) {
        let (Some(share), Some(call)) = (&mut self.screen.share, &mut self.call) else {
            return;
        };
        if share.turn == turn && share.is_started && share.setup.has_sound {
            share.sound = SoundState::On;
            if !call.media.sends(Source::ScreenAudio) {
                call.media
                    .publish(Source::ScreenAudio, screen_audio_outgoing());
            }
        }
    }

    /// The switch goes back to what is really sent.
    pub(super) fn sound_failed(&mut self, turn: u32, now: Duration) {
        let Some(share) = self.screen.share.as_mut().filter(|it| it.turn == turn) else {
            return;
        };
        if !share.setup.has_sound {
            return;
        }
        self.settings.screen.share_audio = false;
        self.actions.push_back(Action::Choose(Choice::NoSound));
        self.notice(Notice::NoSound);
        self.update_sound(now);
    }

    /// The server does not take it any more.
    pub(super) fn sound_ended(&mut self) {
        if let Some(share) = &mut self.screen.share {
            share.sound = SoundState::Off;
            share.setup.has_sound = false;
            self.set_up();
        }
    }

    fn update_sound(&mut self, now: Duration) {
        let is_wanted = self.settings.screen.share_audio;
        let Some(share) = self.screen.share.as_mut().filter(|it| it.is_started) else {
            return;
        };
        if share.setup.has_sound == is_wanted {
            return;
        }
        share.setup.has_sound = is_wanted;
        if is_wanted {
            share.sound = SoundState::Starting;
        } else {
            share.sound = SoundState::Off;
            if let Some(call) = &mut self.call {
                call.media.unpublish(Source::ScreenAudio, now);
            }
        }
        self.set_up();
    }

    /// Another quality was chosen, or the server allows something else.
    pub(super) fn screen_choice_changed(&mut self, now: Duration) {
        self.update_sound(now);
        if let Some(share) = &mut self.screen.share {
            let wanted = self.settings.screen;
            // Whoever asks for something else gets it, and not what was too much before.
            let is_other = (share.choice.height, share.choice.fps, share.choice.mode)
                != (wanted.height, wanted.fps, wanted.mode);
            if is_other {
                share.governor = Governor::default();
            }
            share.choice = wanted;
        }
        self.update_share_quality();
    }

    /// Brings the capture and the encoder in line with the quality of now.
    pub(super) fn update_share_quality(&mut self) {
        let Some(plan) = self.screen_plan() else {
            return;
        };
        if let Some(share) = &mut self.screen.share {
            share.setup.capture = plan.capture;
            share.setup.is_text = self.settings.screen.mode == ScreenMode::Text;
            share.setup.is_sdr = self.settings.screen.force_sdr;
        }
        self.set_up();
        self.send_screen();
    }

    /// How a screen would be shared now, or is.
    #[must_use]
    pub fn share_plan(&self) -> ScreenPlan {
        self.screen_plan().unwrap_or_else(|| {
            let has_h265 = self.has_h265();
            screen_plan(self.settings.screen, &self.limits, None, 0, has_h265)
        })
    }

    /// The pictures per second of a share that is held back, because more or larger ones are
    /// too much at the moment.
    #[must_use]
    pub fn most_framerate(&self) -> Option<u32> {
        let share = self.screen.share.as_ref()?;
        (share.governor.step() > 0).then_some(share.setup.capture.framerate)
    }

    /// A game runs on this computer, or not any more.
    pub fn set_beside_game(&mut self, is_beside_game: bool) {
        self.screen.is_beside_game = is_beside_game;
    }

    /// Whether a share can go out as H.265.
    fn has_h265(&self) -> bool {
        let is_for_everybody = matches!(&self.screen.share, Some(it) if it.is_for_everybody);
        let call = self.call.as_ref();
        !is_for_everybody && call.is_some_and(|call| call.media.can_send(Codec::H265))
    }

    /// Somebody cannot play what is sent. What everybody plays is sent instead, if there is
    /// something like that.
    pub(super) fn picture_unplayable(&mut self, source: Source) {
        let share = self.screen.share.as_mut();
        let is_other = share.is_some_and(|share| {
            let is_h265 = matches!(share.sent, Some((Codec::H265, _)));
            source == Source::Screen
                && is_h265
                && !std::mem::replace(&mut share.is_for_everybody, true)
        });
        if is_other {
            self.update_share_quality();
        }
    }

    fn screen_plan(&self) -> Option<ScreenPlan> {
        let share = self.screen.share.as_ref()?;
        // Only a share that runs is held back; the preview shows what was chosen.
        let step = if share.is_started {
            share.governor.step()
        } else {
            0
        };
        Some(screen_plan(
            self.settings.screen,
            &self.limits,
            share.size,
            step,
            self.has_h265(),
        ))
    }

    /// Sends what is captured with the quality of now, once it was started.
    fn send_screen(&mut self) {
        let Some(plan) = self.screen_plan() else {
            return;
        };
        let limit = self.screen.limit.as_ref().and_then(ShareLimit::bitrate);
        let (Some(call), Some(share)) = (&mut self.call, &mut self.screen.share) else {
            return;
        };
        let Some(size) = share.size.filter(|_| share.is_started) else {
            return;
        };
        let outgoing = self.effort.ease(screen_outgoing(size, &plan, limit));
        share.framerate = outgoing.layers.last().and_then(|layer| layer.max_framerate);
        // Only these two are settled when a picture starts. The capture goes on.
        let settled = (plan.codec, outgoing.sizes.len());
        if call.media.sends(Source::Screen) && share.sent == Some(settled) {
            call.media
                .set_quality(Source::Screen, outgoing.layers, outgoing.keep);
            return;
        }
        share.sent = Some(settled);
        call.media.publish(Source::Screen, outgoing);
        self.say_status();
    }

    /// Holds a share to what the computer and the upload can carry.
    pub(super) fn measure_share(&mut self, counters: &Counters, now: Duration) {
        let mut is_other = false;

        let is_beside_game = self.screen.is_beside_game || self.screen.limit.is_some();
        if let Some(share) = self.screen.share.as_mut().filter(|it| it.is_started)
            && let Some(is_slow) = counters.is_share_overloaded
            && let Some((codec, _)) = share.sent
        {
            let before = &share.governor_read;
            let is_due = before
                .as_ref()
                .is_none_or(|(at, _)| now.saturating_sub(*at) >= Governor::READ_EVERY);
            if is_due {
                let load = Load {
                    is_slow,
                    encode_ms: before.as_ref().and_then(|(_, it)| encode_ms(it, counters)),
                    upload_kbps: counters.upload_kbps,
                    sent_kbps: before.as_ref().and_then(|(at, it)| {
                        kbps((*at, it.picture_bytes), (now, counters.picture_bytes))
                    }),
                    shown: before.as_ref().and_then(|(at, it)| {
                        shown(it, counters, now.saturating_sub(*at), share.framerate)
                    }),
                    is_beside_game,
                };
                share.governor_read = Some((now, *counters));
                let wanted = self.settings.screen;
                let step = share.governor.step();
                let steps = step_count(wanted, &self.limits, codec);
                let strain = strain(load, wanted, &self.limits, codec, step);
                is_other = share.governor.read(strain, steps, now);
            }
        }
        if let Some(limit) = &mut self.screen.limit {
            let before = self.screen.upload;
            let is_due =
                before.is_none_or(|(at, _)| now.saturating_sub(at) >= UPLINK_READ_EVERY / 2);
            if is_due {
                self.screen.upload = Some((now, counters.picture_bytes));
                let sent = before.and_then(|before| kbps(before, (now, counters.picture_bytes)));
                if let (Some(upload), Some(sent)) = (counters.upload_kbps, sent) {
                    let bitrate = limit.bitrate();
                    limit.read(upload, sent);
                    is_other |= limit.bitrate() != bitrate;
                }
            }
        }
        if is_other {
            self.update_share_quality();
        }
    }
}

/// How long a picture took to encode since then. `None` without one.
fn encode_ms(before: &Counters, after: &Counters) -> Option<f64> {
    let pictures = after.share_pictures.checked_sub(before.share_pictures)?;
    let took = after.share_encode_ms.checked_sub(before.share_encode_ms)?;
    let pictures = u32::try_from(pictures).ok().filter(|it| *it > 0)?;
    Some(f64::from(u32::try_from(took).ok()?) / f64::from(pictures))
}

/// How many of the pictures that could have been seen since then were encoded, 1 is all. `None`
/// with so few that it says nothing, and while nobody watches.
fn shown(
    before: &Counters,
    after: &Counters,
    time: Duration,
    framerate: Option<u32>,
) -> Option<f64> {
    /// Pictures per second from which it is something that moves.
    const MOVES: f64 = 10.0;

    let count = |before: u64, after: u64| {
        let count = u32::try_from(after.checked_sub(before)?).ok()?;
        Some(f64::from(count)).filter(|count| *count > 0.0)
    };
    let given = count(before.share_given, after.share_given)?;
    let shown = count(before.share_shown, after.share_shown)?;
    let most = framerate.map_or(f64::INFINITY, |rate| f64::from(rate) * time.as_secs_f64());
    (given >= MOVES * time.as_secs_f64()).then(|| shown / given.min(most))
}

/// `None` if fewer bytes were sent than before: a track went away, or the connection is new.
fn kbps(before: (Duration, u64), after: (Duration, u64)) -> Option<u32> {
    let bits = after.1.checked_sub(before.1)?.checked_mul(8)?;
    let ms = after.0.checked_sub(before.0)?.as_millis();
    let ms = u64::try_from(ms).ok().filter(|ms| *ms > 0)?;
    u32::try_from(bits / ms).ok()
}
