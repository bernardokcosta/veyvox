//! What pages sound like on speakers that somebody chose.
//!
//! Chromium plays on the default device itself, which is the shortest way. It can play on
//! another only if the page asks for it, and pages of others are not asked to. So the sound
//! is taken from it then and played here, two pieces later.

use std::{collections::VecDeque, ffi::c_int, sync::Arc};

use cef::{
    AudioHandler, AudioParameters, Browser, CefString, ChannelLayout, ImplAudioHandler,
    WrapAudioHandler, rc::Rc as _, wrap_audio_handler,
};
use parking_lot::Mutex;
use veyvox_audio::{PIECE, Purpose, Speakers, StereoPiece};

/// Samples a second.
const RATE: c_int = 48_000;
/// Frames in a piece, as CEF counts them.
const FRAMES: c_int = 480;
/// Pieces that are kept so that no gap is heard when one comes late.
const KEPT: usize = 2;
/// Behind that the oldest go: the sound would lag behind what is seen.
const MOST: usize = 6;

/// Where pages are heard. `None` is the default device.
#[derive(Clone, Default)]
pub(crate) struct Device(Arc<Mutex<Option<String>>>);

impl Device {
    pub(crate) fn set(&self, device: Option<String>) {
        *self.0.lock() = device;
    }

    pub(crate) fn is_chosen(&self) -> bool {
        self.0.lock().is_some()
    }
}

/// What came and was not played yet.
#[derive(Default)]
struct Waiting {
    pieces: VecDeque<StereoPiece>,
    is_playing: bool,
}

impl Waiting {
    fn push(&mut self, piece: &StereoPiece) {
        if self.pieces.len() >= MOST {
            self.pieces.pop_front();
        }
        self.pieces.push_back(*piece);
        self.is_playing |= self.pieces.len() >= KEPT;
    }

    /// `None` is silence. After a gap it begins again only when enough is there.
    fn take(&mut self) -> Option<StereoPiece> {
        let piece = self.pieces.pop_front().filter(|_| self.is_playing);
        self.is_playing = piece.is_some();
        piece
    }
}

const _: () = assert!(PIECE == FRAMES as usize, "a piece is ten milliseconds");

/// One page that is heard.
#[derive(Clone, Default)]
pub(crate) struct Voice {
    waiting: Arc<Mutex<Waiting>>,
    speakers: Arc<Mutex<Option<Speakers>>>,
}

wrap_audio_handler! {
    pub(crate) struct Heard {
        device: Device,
        voice: Voice,
    }

    impl AudioHandler {
        fn audio_parameters(
            &self,
            _browser: Option<&mut Browser>,
            params: Option<&mut AudioParameters>,
        ) -> c_int {
            let Some(params) = params else {
                return 0;
            };
            params.channel_layout = ChannelLayout::LAYOUT_STEREO;
            params.sample_rate = RATE;
            params.frames_per_buffer = FRAMES;
            1
        }

        fn on_audio_stream_started(
            &self,
            _browser: Option<&mut Browser>,
            _params: Option<&AudioParameters>,
            _channels: c_int,
        ) {
            let waiting = self.voice.waiting.clone();
            let fill = move |piece: &mut StereoPiece, _| {
                if let Some(next) = waiting.lock().take() {
                    *piece = next;
                }
            };
            let device = self.device.0.lock().clone();
            let ended = |problem| tracing::warn!(%problem, "a page is not heard any more");
            match Speakers::open(device.as_deref(), Purpose::Film, fill, ended) {
                Ok(speakers) => *self.voice.speakers.lock() = Some(speakers),
                Err(problem) => tracing::warn!(%problem, "a page is not heard"),
            }
        }

        fn on_audio_stream_packet(
            &self,
            _browser: Option<&mut Browser>,
            data: *mut *const f32,
            frames: c_int,
            _pts: i64,
        ) {
            if let Some(piece) = piece(data, frames) {
                self.voice.waiting.lock().push(&piece);
            }
        }

        fn on_audio_stream_stopped(&self, _browser: Option<&mut Browser>) {
            let speakers = self.voice.speakers.lock().take();
            drop(speakers);
        }

        fn on_audio_stream_error(
            &self,
            _browser: Option<&mut Browser>,
            message: Option<&CefString>,
        ) {
            tracing::warn!(problem = crate::text::seen(message), "a page is not heard");
        }
    }
}

/// The samples of both sides, in turn.
#[expect(unsafe_code, reason = "CEF gives the samples as pointers")]
fn piece(sides: *mut *const f32, frames: c_int) -> Option<StereoPiece> {
    if frames != FRAMES || sides.is_null() {
        return None;
    }
    // SAFETY: CEF has one pointer for each channel, and two were asked for.
    let [left, right] = unsafe { [*sides, *sides.add(1)] };
    if left.is_null() || right.is_null() {
        return None;
    }
    // SAFETY: each points to as many samples as CEF said, until this returns.
    let (left, right) = unsafe {
        (
            std::slice::from_raw_parts(left, PIECE),
            std::slice::from_raw_parts(right, PIECE),
        )
    };
    let mut piece = [0.0; 2 * PIECE];
    let (pairs, _) = piece.as_chunks_mut::<2>();
    for (pair, (left, right)) in pairs.iter_mut().zip(left.iter().zip(right)) {
        *pair = [*left, *right];
    }
    Some(piece)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(piece: Option<&StereoPiece>) -> Option<f32> {
        piece.map(|piece| piece[0])
    }

    #[test]
    fn a_sound_begins_when_enough_is_there_and_again_after_a_gap() {
        let mut waiting = Waiting::default();
        waiting.push(&[1.0; 2 * PIECE]);
        assert!(waiting.take().is_none());
        waiting.push(&[2.0; 2 * PIECE]);
        waiting.push(&[3.0; 2 * PIECE]);
        assert_eq!(number(waiting.take().as_ref()), Some(2.0));
        assert_eq!(number(waiting.take().as_ref()), Some(3.0));
        assert!(waiting.take().is_none());
        waiting.push(&[4.0; 2 * PIECE]);
        assert!(!waiting.is_playing);
    }

    #[test]
    fn a_sound_never_lags_behind() {
        let mut waiting = Waiting::default();
        for number in 0..20_u8 {
            waiting.push(&[number.into(); 2 * PIECE]);
        }
        assert_eq!(number(waiting.take().as_ref()), Some(14.0));
    }

    #[test]
    fn both_sides_are_taken() {
        let (left, right) = (vec![0.25; PIECE], vec![-0.5; PIECE]);
        let mut sides = [left.as_ptr(), right.as_ptr()];
        let piece = piece(sides.as_mut_ptr(), 480).unwrap();
        assert_eq!(piece[..4], [0.25, -0.5, 0.25, -0.5]);
        assert!(super::piece(sides.as_mut_ptr(), 512).is_none());
    }
}
