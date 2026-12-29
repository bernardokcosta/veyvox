//! Sound that goes into a call and comes out of it.
//!
//! Everything is 48 kHz in pieces of 10 ms, as WebRTC works.

use std::{
    borrow::Cow,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Waker},
};

use cxx::SharedPtr;
use libwebrtc::{
    audio_frame::AudioFrame,
    audio_source::{AudioSourceOptions, native::NativeAudioSource},
    audio_track::RtcAudioTrack,
    media_stream_track::MediaStreamTrack,
    peer_connection_factory::{PeerConnectionFactory, native::PeerConnectionFactoryExt as _},
};
use webrtc_sys::{
    audio_device_controller::ffi as device,
    audio_track::{self as sys, ffi},
};

/// Samples per second.
pub const RATE: u32 = 48_000;
/// Samples of a channel in one piece.
pub const FRAME: usize = 480;
/// What is heard of others has two channels.
pub const CHANNELS_HEARD: usize = 2;

pub(crate) fn take_over_playout() {
    device::set_manual_playout(true);
}

/// Lets everybody who can be heard give their next piece to their [`SoundSink`], before this
/// returns. To be called by whatever plays, once for each 10 ms, and by nobody else.
///
/// Whether anybody can be heard.
#[expect(clippy::must_use_candidate, reason = "most only want it to happen")]
pub fn pull() -> bool {
    // The mix of WebRTC, which knows no volumes, is not used.
    let mut mix = [0; FRAME * CHANNELS_HEARD];
    device::pull_playout(&mut mix)
}

/// A way into the call for sound.
#[derive(Clone)]
pub struct SoundFeed {
    source: NativeAudioSource,
    track: RtcAudioTrack,
    channels: u32,
}

impl SoundFeed {
    pub(crate) fn new(factory: &PeerConnectionFactory, name: &str, channels: u32) -> Self {
        // Without a queue: it goes on at once, on the thread that brings it.
        let source = NativeAudioSource::new(AudioSourceOptions::default(), RATE, channels, 0);
        Self {
            track: factory.create_audio_track(name, source.clone()),
            source,
            channels,
        }
    }

    pub(crate) fn track(&self) -> MediaStreamTrack {
        MediaStreamTrack::Audio(self.track.clone())
    }

    /// The next 10 ms, the channels in turn.
    pub fn push(&self, samples: &[i16]) {
        let frame = AudioFrame {
            data: Cow::Borrowed(samples),
            sample_rate: RATE,
            num_channels: self.channels,
            samples_per_channel: u32::try_from(FRAME).unwrap_or_default(),
        };
        // Without a queue there is nothing to wait for.
        let pushed = pin!(self.source.capture_frame(&frame));
        if let Poll::Ready(Err(error)) = pushed.poll(&mut Context::from_waker(Waker::noop())) {
            tracing::debug!(error = error.message, "sound was not taken");
        }
    }
}

/// Gets what somebody says.
pub trait SoundSink: Send + Sync {
    /// The next 10 ms, two channels in turn. Called from [`pull`].
    fn samples(&self, samples: &[i16]);
}

struct Ear(Arc<dyn SoundSink>);

impl sys::AudioSink for Ear {
    fn on_data(&self, data: &[i16], _rate: i32, _channels: usize, _frames: usize) {
        self.0.samples(data);
    }
}

/// Listens to a track for as long as it is kept.
pub(crate) struct Listening {
    track: SharedPtr<ffi::AudioTrack>,
    sink: SharedPtr<ffi::NativeAudioSink>,
}

impl Listening {
    pub(crate) fn new(track: &RtcAudioTrack, sink: Arc<dyn SoundSink>) -> Self {
        #[expect(unsafe_code, reason = "a cast in C++")]
        // SAFETY: the type says that it is a track with sound.
        let track = unsafe { ffi::media_to_audio(track.sys_handle()) };
        let ear = Box::new(sys::AudioSinkWrapper::new(Arc::new(Ear(sink))));
        let sink = ffi::new_native_audio_sink(ear, RATE.cast_signed(), 2);
        track.add_sink(&sink);
        Self { track, sink }
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.track.remove_sink(&self.sink);
    }
}
