//! Everything that is heard at once: people, shared screens, and sounds of the app.

use std::{
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use veyvox_audio::{
    StereoPiece,
    mix::{Mixer, Source as Sound},
};
use veyvox_call::engine::{EngineNews, Playing, SpeakerSetup};
use veyvox_protocol::media::Source;
use veyvox_rtc::{CHANNELS_HEARD, FRAME, Remote, SoundSink};
use veyvox_voice::Speech;

use crate::{clips::Played, echo::Echo, news::News, samples, voices::Voices};

/// How long the speakers stay open for the next sound.
const LINGER: Duration = Duration::from_millis(1500);

fn volume_of(setup: &SpeakerSetup, remote: Remote) -> u16 {
    let volumes = if remote.source == Source::Microphone {
        &setup.voices
    } else {
        &setup.shares
    };
    volumes.get(&remote.user_id).copied().unwrap_or(100)
}

struct Ear {
    sound: Sound,
    /// What came since the last piece was played.
    piece: Option<StereoPiece>,
    /// Only for voices.
    speech: Option<Speech>,
}

/// Hears one person, or what is shared by one.
struct Listener {
    remote: Remote,
    ear: Mutex<Ear>,
    voices: Arc<Voices>,
}

impl SoundSink for Listener {
    fn samples(&self, samples: &[i16]) {
        let mut piece = [0.0; FRAME * CHANNELS_HEARD];
        samples::from_whole(samples, &mut piece);

        let mut ear = self.ear.lock();
        let speaks = ear.speech.as_mut().map(|it| it.hear_stereo(&piece));
        ear.piece = Some(piece);
        drop(ear);
        if let Some(speaks) = speaks {
            self.voices.set(self.remote.user_id, speaks);
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if self.remote.source == Source::Microphone {
            self.voices.set(self.remote.user_id, false);
        }
    }
}

struct State {
    /// `None` outside of a call.
    setup: Option<SpeakerSetup>,
    listeners: Vec<Weak<Listener>>,
    clips: Vec<Played>,
    /// Where sounds are heard outside of a call.
    device: Option<String>,
    /// When the last sound ended.
    quiet_since: Option<Instant>,
}

/// What is heard, whichever speakers play it.
pub(crate) struct Room {
    state: Mutex<State>,
    mixer: Mutex<Mixer>,
    voices: Arc<Voices>,
    echo: Arc<Echo>,
    news: News,
}

/// Which speakers are needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Needed {
    /// `None` for those of the system.
    pub(crate) device: Option<String>,
    /// How long, if only for a sound that could come.
    pub(crate) lingers: Option<Duration>,
}

impl Room {
    pub(crate) fn new(voices: Arc<Voices>, echo: Arc<Echo>, news: News) -> Self {
        Self {
            state: Mutex::new(State {
                setup: None,
                listeners: Vec::new(),
                clips: Vec::new(),
                device: None,
                quiet_since: None,
            }),
            mixer: Mutex::default(),
            voices,
            echo,
            news,
        }
    }

    /// Hears others in another way from now on.
    pub(crate) fn set(&self, setup: Option<SpeakerSetup>) {
        let mut state = self.state.lock();
        if let Some(setup) = &setup {
            for listener in state.listeners.iter().filter_map(Weak::upgrade) {
                let volume = volume_of(setup, listener.remote);
                listener.ear.lock().sound.set_volume(volume);
            }
            let mut mixer = self.mixer.lock();
            mixer.set_volume(setup.volume);
            mixer.set_attenuation(setup.attenuation);
        }
        state.setup = setup;
    }

    /// Hears one more.
    pub(crate) fn listen(&self, remote: Remote) -> Arc<dyn SoundSink> {
        let mut state = self.state.lock();
        let setup = state.setup.as_ref();
        let volume = setup.map_or(100, |setup| volume_of(setup, remote));
        let is_voice = remote.source == Source::Microphone;
        let listener = Arc::new(Listener {
            remote,
            ear: Mutex::new(Ear {
                sound: if is_voice {
                    Sound::voice(volume)
                } else {
                    Sound::share(volume)
                },
                piece: None,
                speech: is_voice.then(Speech::new),
            }),
            voices: Arc::clone(&self.voices),
        });
        state.listeners.retain(|it| it.strong_count() > 0);
        state.listeners.push(Arc::downgrade(&listener));
        listener
    }

    /// Plays a sound.
    pub(crate) fn play(&self, playing: &Playing, clip: Played) {
        let mut state = self.state.lock();
        state.clips.retain(|it| it.id != clip.id);
        state.clips.push(clip);
        state.device.clone_from(&playing.device);
    }

    pub(crate) fn play_at(&self, id: u32, volume: u16) {
        let mut state = self.state.lock();
        for clip in state.clips.iter_mut().filter(|it| it.id == id) {
            clip.source.set_volume(volume);
        }
    }

    pub(crate) fn hush(&self, id: u32) {
        let mut state = self.state.lock();
        for clip in state.clips.iter_mut().filter(|it| it.id == id) {
            clip.hush();
        }
    }

    /// There are no speakers. Whoever waits for a sound to end does not wait for them.
    pub(crate) fn cannot_play(&self) {
        let clips = std::mem::take(&mut self.state.lock().clips);
        for clip in clips {
            self.news.tell(EngineNews::Played {
                id: clip.id,
                was_heard: false,
            });
        }
    }

    /// Which speakers are needed, if any.
    pub(crate) fn needs(&self, now: Instant) -> Option<Needed> {
        let state = self.state.lock();
        if let Some(setup) = &state.setup {
            return Some(Needed {
                device: setup.device.clone(),
                lingers: None,
            });
        }
        let lingers = if state.clips.is_empty() {
            let left = LINGER.checked_sub(now.saturating_duration_since(state.quiet_since?))?;
            Some(left)
        } else {
            None
        };
        Some(Needed {
            device: state.device.clone(),
            lingers,
        })
    }

    /// Fills the next piece of the speakers. `true` if the last sound just ended.
    pub(crate) fn fill(&self, piece: &mut StereoPiece, latency: Duration) -> bool {
        // Everybody gives what they said since the last time, on this thread.
        veyvox_rtc::pull();
        let has_ended = self.mix(piece);

        let mut whole = [0; FRAME * CHANNELS_HEARD];
        samples::to_whole(piece, &mut whole);
        self.echo.played(&mut whole, latency);
        has_ended
    }

    fn mix(&self, piece: &mut StereoPiece) -> bool {
        let others_speak = self.voices.others_speak();
        let mut state = self.state.lock();
        let mut mixer = self.mixer.lock();
        mixer.set_speaking(others_speak);
        for listener in state.listeners.iter().filter_map(Weak::upgrade) {
            let mut ear = listener.ear.lock();
            if let Some(came) = ear.piece.take() {
                mixer.add(&mut ear.sound, &came);
            }
        }

        let had_clips = !state.clips.is_empty();
        state.clips.retain_mut(|clip| {
            let Some(next) = clip.take() else {
                self.news.tell(EngineNews::Played {
                    id: clip.id,
                    was_heard: true,
                });
                return false;
            };
            mixer.add(&mut clip.source, &next);
            true
        });
        mixer.take(piece);

        let has_ended = had_clips && state.clips.is_empty();
        if has_ended {
            state.quiet_since = Some(Instant::now());
        }
        has_ended
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;
    use veyvox_audio::PIECE;
    use veyvox_call::engine::Clip;
    use veyvox_domain::ids::UserId;

    use super::*;

    const BOB: UserId = UserId::new(2);
    const VOICE: Remote = Remote {
        user_id: BOB,
        source: Source::Microphone,
    };

    fn room() -> (Room, mpsc::Receiver<EngineNews>) {
        let (tell, told) = mpsc::channel(64);
        let news = News::new(tell);
        let voices = Arc::new(Voices::new(news.clone()));
        (Room::new(voices, Arc::default(), news), told)
    }

    fn setup(volume: u16) -> SpeakerSetup {
        SpeakerSetup {
            volume,
            ..SpeakerSetup::default()
        }
    }

    /// The last sample that is heard after half a second in which everybody is this loud.
    fn heard(room: &Room, sinks: &[&dyn SoundSink]) -> f32 {
        let mut piece = [0.0; 2 * PIECE];
        for _ in 0..50 {
            for sink in sinks {
                sink.samples(&[3_277; 2 * PIECE]);
            }
            room.mix(&mut piece);
        }
        piece[2 * PIECE - 1]
    }

    fn playing(id: u32) -> Playing {
        Playing {
            id,
            clip: Clip::Tone,
            volume: 100,
            repeats: false,
            device: Some("headset".to_owned()),
        }
    }

    #[test]
    fn people_are_heard_as_loud_as_somebody_wants() {
        let (room, _told) = room();
        room.set(Some(setup(100)));
        let bob = room.listen(VOICE);
        let usual = heard(&room, &[&*bob]);
        assert!(usual > 0.1, "{usual}");

        let mut quieter = setup(100);
        quieter.voices.insert(BOB, 50);
        room.set(Some(quieter));
        let half = heard(&room, &[&*bob]);
        assert!((half - usual / 2.0).abs() < 0.01, "{half}");

        room.set(Some(setup(0)));
        assert!(heard(&room, &[&*bob]).abs() < 1e-3);
    }

    #[test]
    fn a_share_is_quieter_while_somebody_speaks() {
        let (room, _told) = room();
        room.set(Some(SpeakerSetup {
            attenuation: 80,
            ..setup(100)
        }));
        let share = room.listen(Remote {
            user_id: BOB,
            source: Source::ScreenAudio,
        });
        let usual = heard(&room, &[&*share]);

        let mut silent = setup(100);
        silent.attenuation = 80;
        silent.voices.insert(BOB, 0);
        room.set(Some(silent));
        let voice = room.listen(VOICE);
        let quieter = heard(&room, &[&*share, &*voice]);

        assert!((quieter - usual / 5.0).abs() < 0.01, "{quieter} of {usual}");
    }

    #[test]
    fn who_speaks_is_told_and_stops_when_they_are_gone() {
        let (room, mut told) = room();
        let bob = room.listen(VOICE);
        heard(&room, &[&*bob]);
        drop(bob);

        let speaking = |others: &[UserId]| EngineNews::Speaking {
            own: false,
            others: others.to_vec(),
        };
        assert_eq!(told.try_recv().unwrap(), speaking(&[BOB]));
        assert_eq!(told.try_recv().unwrap(), speaking(&[]));
    }

    #[test]
    fn a_sound_is_heard_by_who_is_deaf_and_its_end_is_told() {
        let (room, mut told) = room();
        room.set(Some(setup(0)));
        let clip = Played::new(&playing(7), vec![[0.1; 2]; 2 * PIECE]);
        room.play(&playing(7), clip);

        let mut piece = [0.0; 2 * PIECE];
        assert!(!room.mix(&mut piece));
        assert!(piece[0] > 0.1);
        assert!(!room.mix(&mut piece));
        assert!(room.mix(&mut piece));

        let was_heard = true;
        assert_eq!(
            told.try_recv().unwrap(),
            EngineNews::Played { id: 7, was_heard }
        );
    }

    #[test]
    fn speakers_are_needed_for_a_call_or_a_sound_and_a_moment_longer() {
        let (room, _told) = room();
        let now = Instant::now();
        assert_eq!(room.needs(now), None);

        room.play(&playing(1), Played::new(&playing(1), vec![[0.1; 2]; 10]));
        let headset = |lingers| {
            Some(Needed {
                device: Some("headset".to_owned()),
                lingers,
            })
        };
        assert_eq!(room.needs(now), headset(None));

        let mut piece = [0.0; 2 * PIECE];
        room.mix(&mut piece);
        assert!(room.mix(&mut piece));
        let needed = room.needs(Instant::now()).unwrap();
        assert!(needed.lingers.is_some_and(|left| left <= LINGER));
        assert_eq!(room.needs(Instant::now() + LINGER), None);

        room.set(Some(setup(100)));
        let call = Needed {
            device: None,
            lingers: None,
        };
        assert_eq!(room.needs(now), Some(call));
    }

    #[test]
    fn a_sound_nobody_can_play_is_over() {
        let (room, mut told) = room();
        room.play(&playing(3), Played::new(&playing(3), vec![[0.1; 2]; 10]));
        room.cannot_play();

        let was_heard = false;
        assert_eq!(
            told.try_recv().unwrap(),
            EngineNews::Played { id: 3, was_heard }
        );
        assert_eq!(room.needs(Instant::now()), None);
    }
}
