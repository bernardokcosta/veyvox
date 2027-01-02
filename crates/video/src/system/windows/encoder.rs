//! Encodes H.264 and H.265 with the graphics card.

use std::{
    collections::VecDeque,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
};

use windows::{
    Win32::{
        Graphics::Direct3D11::ID3D11Texture2D,
        Media::MediaFoundation::{
            CODECAPI_AVEncCommonBufferSize, CODECAPI_AVEncCommonMeanBitRate,
            CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncH264CABACEnable,
            CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize,
            CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, ICodecAPI, IMFSample,
            IMFShutdown, IMFTransform, MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY,
            MF_MT_AVG_BITRATE, MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_MPEG2_PROFILE,
            MF_TRANSFORM_ASYNC_UNLOCK, MFCreateDXGISurfaceBuffer, MFCreateSample,
            MFSampleExtension_CleanPoint, MFT_MESSAGE_COMMAND_FLUSH,
            MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_END_STREAMING,
            MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER, MFVideoFormat_NV12,
            eAVEncCommonRateControlMode_CBR, eAVEncH264VProfile_ConstrainedBase,
            eAVEncH264VProfile_High, eAVEncH265VProfile_Main_420_8,
        },
        System::Variant::VARIANT,
    },
    core::{Error, GUID, Interface as _, Result},
};

use super::{
    bring::{Bringer, on_card},
    card::{Card, hurry},
    events, media,
    surface::{CardPicture, Colours, Pool, Taken},
};
use crate::{
    CodecError, Encoded, Encoder, EncoderOutput, EncoderSetup, Picture, Profile, Stamp, annex_b,
    inbox::{Inbox, Task, Waiting},
};

/// How many pictures the encoder has at once. More than this is only delay.
const MOST_INSIDE: u32 = 3;
/// How many textures there are for them: some encoders look at a picture a little longer than
/// until they have made something of it.
const TEXTURES: usize = 8;
/// Seconds between key frames nobody asked for. WebRTC asks when somebody needs one.
const KEY_FRAME_PAUSE: u32 = 60;
/// What the time of a picture is counted in, for each millisecond.
const TICKS: i64 = 10_000;

/// An encoder of the graphics card.
pub(super) struct CardEncoder {
    name: String,
    profile: Profile,
    running: Option<Running>,
}

struct Running {
    inbox: Arc<Inbox>,
    output: Arc<dyn EncoderOutput>,
    thread: Option<JoinHandle<()>>,
}

impl CardEncoder {
    pub(super) fn new(name: String, profile: Profile) -> Self {
        Self {
            name,
            profile,
            running: None,
        }
    }
}

impl Encoder for CardEncoder {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn is_hardware(&self) -> bool {
        true
    }

    fn holds_rate(&self) -> bool {
        true
    }

    fn start(
        &mut self,
        setup: &EncoderSetup,
        output: Arc<dyn EncoderOutput>,
    ) -> std::result::Result<(), CodecError> {
        self.stop();
        let setup = EncoderSetup {
            profile: self.profile,
            rate: setup.rate.max(1),
            ..*setup
        };
        if setup.size != setup.size.even() {
            return Err(CodecError::Unsupported("a picture with an odd side"));
        }

        let inbox = Arc::new(Inbox::new(&setup));
        let (tell, told) = mpsc::sync_channel(1);
        let of_thread = (Arc::clone(&inbox), Arc::clone(&output));
        let thread = thread::Builder::new()
            .name("encoder".into())
            .spawn(move || {
                let (inbox, output) = of_thread;
                hurry();
                match Session::open(&setup, &inbox, output) {
                    Ok(mut session) => {
                        // Whoever started it waits for this.
                        let _ = tell.send(Ok(()));
                        session.work(&inbox);
                    }
                    Err(error) => {
                        let _ = tell.send(Err(error));
                    }
                }
            })
            .map_err(|error| CodecError::Failed(error.to_string()))?;
        let opened = told.recv().unwrap_or_else(|_| Err(Error::empty()));
        self.running = Some(Running {
            inbox,
            output,
            thread: Some(thread),
        });
        opened.map_err(|error| {
            self.stop();
            CodecError::Failed(error.to_string())
        })
    }

    fn encode(
        &mut self,
        picture: Arc<dyn Picture>,
        stamp: Stamp,
        is_key: bool,
    ) -> std::result::Result<(), CodecError> {
        let running = self
            .running
            .as_ref()
            .ok_or(CodecError::Unsupported("to encode before it started"))?;
        let late = running.inbox.offer(Waiting {
            picture,
            stamp,
            is_key,
        })?;
        if let Some(late) = late {
            running.output.dropped(late);
        }
        Ok(())
    }

    fn set_rate(&mut self, bitrate: u32, _rate: f64) {
        if let Some(running) = &self.running {
            running.inbox.set_rate(bitrate);
        }
    }

    fn stop(&mut self) {
        self.running = None;
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.inbox.stop();
        if self.thread.take().is_some_and(|one| one.join().is_err()) {
            tracing::error!("the thread of an encoder failed");
        }
    }
}

/// A picture that the encoder has.
struct Inside {
    time: i64,
    stamp: Stamp,
}

/// An open encoder, on its thread.
struct Session {
    card: Arc<Card>,
    codec: IMFTransform,
    settings: ICodecAPI,
    output: Arc<dyn EncoderOutput>,
    setup: EncoderSetup,
    /// What has to come before a key frame, if the encoder does not write it itself.
    sequence: Vec<u8>,
    pool: Pool,
    bringer: Bringer,
    /// In the order they went in. None comes out before one that went in earlier.
    inside: VecDeque<Inside>,
    last: i64,
    /// Textures of the last pictures, which the encoder may still look at.
    recent: VecDeque<Kept>,
}

/// What keeps a texture from being written to.
#[expect(dead_code, reason = "only kept")]
enum Kept {
    Own(Taken),
    Lent(Arc<CardPicture>),
}

impl Session {
    fn open(
        setup: &EncoderSetup,
        inbox: &Arc<Inbox>,
        output: Arc<dyn EncoderOutput>,
    ) -> Result<Self> {
        let card = Card::get()?;
        let found = media::encoders(&card, setup.profile)?;
        let activate = found.first().ok_or_else(Error::empty)?;

        // SAFETY: everything that is given lives until the calls return. The manager is kept by
        // the encoder, which counts it.
        let (codec, settings) = unsafe {
            let codec: IMFTransform = activate.ActivateObject()?;
            let attributes = codec.GetAttributes()?;
            attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            // Not every encoder knows it here; the setting below says the same.
            let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
            codec.ProcessMessage(
                MFT_MESSAGE_SET_D3D_MANAGER,
                card.manager()?.as_raw() as usize,
            )?;
            let settings: ICodecAPI = codec.cast()?;
            (codec, settings)
        };
        let mut session = Self {
            pool: Pool::new(Arc::clone(&card), setup.size, TEXTURES),
            card,
            codec,
            settings,
            output,
            setup: *setup,
            sequence: Vec::new(),
            bringer: Bringer::default(),
            inside: VecDeque::new(),
            last: 0,
            recent: VecDeque::new(),
        };
        session.configure()?;
        events::listen(session.codec.cast()?, Arc::clone(inbox))?;
        // SAFETY: they take nothing.
        unsafe {
            let codec = &session.codec;
            codec.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            codec.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        Ok(session)
    }

    fn set(&self, setting: &GUID, value: &VARIANT) -> Result<()> {
        // SAFETY: both live until the call returns.
        unsafe { self.settings.SetValue(setting, value) }
    }

    fn configure(&mut self) -> Result<()> {
        let &EncoderSetup {
            size,
            rate,
            bitrate,
            profile,
            ..
        } = &self.setup;
        let constant = eAVEncCommonRateControlMode_CBR.0.cast_unsigned();
        // An encoder that refuses one of these still encodes, only not as well.
        for (what, setting, value) in [
            (
                "a constant bitrate",
                &CODECAPI_AVEncCommonRateControlMode,
                VARIANT::from(constant),
            ),
            (
                "the bitrate",
                &CODECAPI_AVEncCommonMeanBitRate,
                VARIANT::from(bitrate),
            ),
            (
                "how much one picture may take",
                &CODECAPI_AVEncCommonBufferSize,
                VARIANT::from(buffer(bitrate, rate)),
            ),
            (
                "low latency",
                &CODECAPI_AVLowLatencyMode,
                VARIANT::from(true),
            ),
            (
                "few key frames",
                &CODECAPI_AVEncMPVGOPSize,
                VARIANT::from(rate * KEY_FRAME_PAUSE),
            ),
            (
                "no pictures that wait for later ones",
                &CODECAPI_AVEncMPVDefaultBPictureCount,
                VARIANT::from(0_u32),
            ),
            (
                "the better way to write numbers",
                &CODECAPI_AVEncH264CABACEnable,
                VARIANT::from(profile == Profile::High),
            ),
        ] {
            if let Err(error) = self.set(setting, &value) {
                tracing::debug!(what, %error, "the encoder refuses a setting");
            }
        }

        let made = media::media_type(&media::format(profile), size, rate)?;
        let tools = match profile {
            Profile::ConstrainedBaseline => eAVEncH264VProfile_ConstrainedBase.0,
            Profile::High => eAVEncH264VProfile_High.0,
            Profile::Hevc => eAVEncH265VProfile_Main_420_8.0,
        };
        let given = media::media_type(&MFVideoFormat_NV12, size, rate)?;
        // SAFETY: they take only values and types that live long enough.
        unsafe {
            made.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            made.SetUINT32(&MF_MT_MPEG2_PROFILE, tools.cast_unsigned())?;
            self.codec.SetOutputType(0, &made, 0)?;
            self.codec.SetInputType(0, &given, 0)?;
        }
        self.read_sequence();
        Ok(())
    }

    fn read_sequence(&mut self) {
        // SAFETY: the buffer is as large as the encoder says, and lives until it is filled.
        let sequence = unsafe {
            self.codec.GetOutputCurrentType(0).and_then(|kind| {
                let length = kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)?;
                let mut bytes = vec![0; length as usize];
                kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut bytes, None)?;
                Ok(bytes)
            })
        };
        if let Ok(sequence) = sequence {
            self.sequence = sequence;
        }
    }

    /// Works until it is told to stop or something fails.
    fn work(&mut self, inbox: &Inbox) {
        loop {
            let done = match inbox.wait(MOST_INSIDE) {
                Task::Stop => return,
                Task::Take => self.take(inbox),
                Task::LeaveOut(stamp) => {
                    self.output.dropped(stamp);
                    Ok(())
                }
                Task::Give(waiting, bitrate) => {
                    if let Some(bitrate) = bitrate {
                        self.allow(bitrate);
                    }
                    self.give(&waiting)
                }
            };
            if let Err(error) = done {
                tracing::warn!(%error, "the encoder of the graphics card failed");
                inbox.fail(error.to_string());
            }
        }
    }

    fn allow(&self, bitrate: u32) {
        // Without it, as with some encoders, only the sizes of the pictures differ more.
        let _ = self.set(
            &CODECAPI_AVEncCommonBufferSize,
            &VARIANT::from(buffer(bitrate, self.setup.rate)),
        );
        let value = VARIANT::from(bitrate);
        if let Err(error) = self.set(&CODECAPI_AVEncCommonMeanBitRate, &value) {
            // It goes on with the last one.
            tracing::warn!(bitrate, %error, "the encoder refuses a bitrate");
        }
    }

    fn give(&mut self, waiting: &Waiting) -> Result<()> {
        if waiting.is_key {
            self.set(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1_u32))?;
        }
        let (texture, kept) = self.texture_of(&waiting.picture)?;
        self.recent.push_back(kept);
        while self.recent.len() >= TEXTURES {
            self.recent.pop_front();
        }

        // Later than the last one, whatever the clock says.
        let time = (waiting.stamp.render_ms * TICKS).max(self.last + 1);
        self.last = time;
        // SAFETY: the sample and its buffer count the texture for as long as they need it.
        unsafe {
            let sample = MFCreateSample()?;
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, &texture, 0, false)?;
            buffer.SetCurrentLength(buffer.GetMaxLength()?)?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(1000 * TICKS / i64::from(self.setup.rate))?;
            self.codec.ProcessInput(0, &sample, 0)?;
        }
        self.inside.push_back(Inside {
            time,
            stamp: waiting.stamp,
        });
        Ok(())
    }

    /// The picture on this card, in the size and format of the encoder.
    fn texture_of(&mut self, picture: &Arc<dyn Picture>) -> Result<(ID3D11Texture2D, Kept)> {
        let size = self.setup.size;
        if let Some(picture) = on_card(&self.card, picture)
            && picture.is_whole(size)
        {
            return Ok((picture.surface.texture.clone(), Kept::Lent(picture)));
        }

        let taken = self.pool.take()?.ok_or_else(Error::empty)?;
        self.bringer
            .bring(&self.card, picture, taken.texture(), size, Colours::Bt709)?;
        Ok((taken.texture().clone(), Kept::Own(taken)))
    }

    fn take(&mut self, inbox: &Inbox) -> Result<()> {
        let sample = match media::take_output(&self.codec, None) {
            Ok(sample) => sample.ok_or_else(Error::empty)?,
            Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                // SAFETY: the type is the one it offers.
                unsafe {
                    let kind = self.codec.GetOutputAvailableType(0, 0)?;
                    self.codec.SetOutputType(0, &kind, 0)?;
                }
                self.read_sequence();
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        // SAFETY: they take nothing.
        let (time, is_key) = unsafe {
            (
                sample.GetSampleTime()?,
                sample
                    .GetUINT32(&MFSampleExtension_CleanPoint)
                    .unwrap_or_default()
                    == 1,
            )
        };

        // What went in before this and did not come out was left out by the encoder.
        while let Some(late) = self.inside.pop_front_if(|one| one.time < time) {
            inbox.spent(0);
            self.output.dropped(late.stamp);
        }
        match self.inside.pop_front_if(|one| one.time == time) {
            Some(own) => self.deliver(&sample, own.stamp, is_key, inbox),
            None => Ok(()),
        }
    }

    fn deliver(&self, sample: &IMFSample, stamp: Stamp, is_key: bool, inbox: &Inbox) -> Result<()> {
        media::with_bytes(sample, |bytes| {
            inbox.spent(bytes.len());
            let complete: Vec<u8>;
            let needs_sequence = is_key && !annex_b::has_sequence(self.setup.profile, bytes);
            let bytes = if needs_sequence && !self.sequence.is_empty() {
                complete = [&self.sequence, bytes].concat();
                &complete
            } else {
                bytes
            };
            self.output.encoded(Encoded {
                stamp,
                size: self.setup.size,
                is_key,
                bytes,
            });
        })
    }
}

/// How many bytes the encoder may save up for one picture: somewhat more than its share. By
/// itself an encoder of AMD takes up to fifty times as much when a screen begins to move, and
/// nothing else comes through until that was sent.
const fn buffer(bitrate: u32, rate: u32) -> u32 {
    let share = bitrate / (if rate == 0 { 1 } else { rate }) / 8;
    share + share / 3
}

impl Drop for Session {
    fn drop(&mut self) {
        // What fails here is gone anyway.
        // SAFETY: they take nothing, and nothing uses the encoder afterwards.
        unsafe {
            let _ = self.codec.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self
                .codec
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(codec) = self.codec.cast::<IMFShutdown>() {
                let _ = codec.Shutdown();
            }
        }
    }
}
