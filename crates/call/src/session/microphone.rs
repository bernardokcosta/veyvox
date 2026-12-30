//! The voice of this client, and how it hears the others.

use std::{collections::BTreeMap, time::Duration};

use veyvox_protocol::media::Source;

use super::{Action, Choice, Notice, Session, Turn};
use crate::{
    engine::{Keep, MicrophoneSetup, Problem, SpeakerSetup},
    quality::{microphone_layer, microphone_outgoing},
    settings::{FULL_VOLUME, MOST_VOLUME},
};

#[derive(Debug, Default)]
pub(super) struct Microphone {
    turn: Turn,
    /// It was wanted in this call: from then on it stays open, and is silent while muted.
    /// A microphone is not opened for silence.
    is_used: bool,
    is_open: bool,
    /// Why there is none. Only the person asks again, unless none was there: then a new one
    /// is used.
    refused: Option<Problem>,
    /// Those of the computer, by their ids.
    there: Vec<String>,
}

impl Microphone {
    pub(super) const fn is_denied(&self) -> bool {
        self.refused.is_some()
    }

    /// The engine ended.
    pub(super) const fn closed(&mut self) {
        self.is_open = false;
    }

    /// The next call starts anew, and asks again.
    pub(super) const fn reset(&mut self) {
        self.is_used = false;
        self.is_open = false;
        self.refused = None;
        self.turn.next();
    }
}

impl Session {
    /// Tries once more to use a microphone that could not be.
    pub fn retry_microphone(&mut self, now: Duration) {
        self.microphone.refused = None;
        self.microphone.turn.next();
        self.own_changed(now);
    }

    /// Some microphones are there. If the call had none, it uses one that is new.
    pub(super) fn microphones_changed(&mut self, there: Vec<String>, now: Duration) {
        let is_new = there.iter().any(|id| !self.microphone.there.contains(id));
        self.microphone.there = there;
        if is_new && self.microphone.refused == Some(Problem::Missing) {
            self.retry_microphone(now);
        }
    }

    /// Whether nothing of the microphone reaches the others, whoever decided it.
    pub(super) const fn is_microphone_silent(&self) -> bool {
        let imposed = self.around.imposed;
        self.own.is_muted
            || self.own.is_deafened
            || imposed.is_muted
            || imposed.is_deafened
            || self.microphone.is_denied()
    }

    /// Opens the microphone from now on, if it has something to do.
    pub(super) const fn use_microphone(&mut self) {
        if !self.is_microphone_silent() {
            self.microphone.is_used = true;
        }
    }

    pub(super) fn microphone_setup(&self) -> Option<MicrophoneSetup> {
        let is_silenced = self.is_microphone_silent();
        if self.microphone.is_denied() || (is_silenced && !self.microphone.is_used) {
            return None;
        }
        let settings = &self.settings;
        Some(MicrophoneSetup {
            turn: self.microphone.turn.0,
            device: settings.microphone.clone(),
            is_silenced,
            volume: settings.input_volume.min(MOST_VOLUME),
            cancels_echo: settings.echo_cancellation,
            suppresses_noise: !settings.noise_suppression,
            levels: settings.auto_gain_control,
            isolates_voice: settings.noise_suppression,
            // A key that is held says better than any level when somebody speaks.
            gate: (settings.gate && !self.own.is_push_to_talk)
                .then_some(settings.gate_threshold_db),
        })
    }

    pub(super) fn speaker_setup(&self) -> SpeakerSetup {
        let settings = &self.settings;
        let is_deaf = self.own.is_deafened || self.around.imposed.is_deafened;
        let mut voices = settings.volumes.clone();
        voices.extend(self.silenced.iter().map(|user_id| (*user_id, 0)));
        voices.retain(|_, volume| *volume != FULL_VOLUME);
        let mut shares = self.share_volumes.clone();
        shares.extend(self.silenced_shares.iter().map(|user_id| (*user_id, 0)));
        shares.retain(|_, volume| *volume != FULL_VOLUME);
        SpeakerSetup {
            device: settings.speakers.clone(),
            volume: if is_deaf {
                0
            } else {
                settings.output_volume.min(MOST_VOLUME)
            },
            voices: capped(voices),
            shares: capped(shares),
            attenuation: if settings.attenuation {
                settings.attenuation_strength.min(100)
            } else {
                0
            },
        }
    }

    pub(super) fn microphone_opened(&mut self, turn: u32) {
        if turn != self.microphone.turn.0 {
            return;
        }
        self.microphone.is_open = true;
        self.send_microphone();
    }

    /// Sends it, if there is a call for it and it is not sent already.
    pub(super) fn send_microphone(&mut self) {
        let kbps = self.around.voice_kbps;
        if let Some(call) = &mut self.call
            && self.microphone.is_open
            && !call.media.sends(Source::Microphone)
        {
            call.media
                .publish(Source::Microphone, microphone_outgoing(kbps));
        }
    }

    pub(super) fn microphone_failed(&mut self, turn: u32, problem: Problem, now: Duration) {
        if turn != self.microphone.turn.0 || self.microphone.is_denied() {
            return;
        }
        let was_open = std::mem::take(&mut self.microphone.is_open);
        if problem == Problem::Missing && self.settings.microphone.is_some() {
            // The change of the setting opens the one of the system.
            self.settings.microphone = None;
            self.microphone.turn.next();
            self.actions
                .push_back(Action::Choose(Choice::DefaultMicrophone));
            self.notice(Notice::OtherMicrophone);
            self.set_up();
            return;
        }
        self.notice(if was_open {
            Notice::MicrophoneLost(problem)
        } else {
            Notice::NoMicrophone(problem)
        });
        self.microphone.refused = Some(problem);
        if let Some(call) = &mut self.call {
            call.media.unpublish(Source::Microphone, now);
        }
        self.own_changed(now);
    }

    pub(super) fn update_voice_quality(&mut self) {
        let layers = vec![microphone_layer(self.around.voice_kbps)];
        if let Some(call) = &mut self.call {
            call.media
                .set_quality(Source::Microphone, layers, Keep::Balanced);
        }
    }
}

fn capped<K: Ord>(volumes: BTreeMap<K, u16>) -> BTreeMap<K, u16> {
    let volumes = volumes.into_iter();
    volumes
        .map(|(whose, volume)| (whose, volume.min(MOST_VOLUME)))
        .collect()
}
