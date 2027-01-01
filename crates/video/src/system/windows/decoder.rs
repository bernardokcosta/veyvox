//! Decodes H.264 and H.265 with the graphics card, through the decoder of Windows.

use std::{ptr, slice, sync::Arc};

use windows::{
    Win32::{
        Graphics::{
            Direct3D11::{
                D3D11_DECODER_PROFILE_H264_VLD_NOFGT, D3D11_DECODER_PROFILE_HEVC_VLD_MAIN,
                D3D11_TEXTURE2D_DESC, ID3D11Texture2D,
            },
            Dxgi::Common::DXGI_FORMAT_NV12,
        },
        Media::MediaFoundation::{
            CLSID_MSH264DecoderMFT, IMFDXGIBuffer, IMFMediaType, IMFSample, IMFTransform,
            MF_E_NO_MORE_TYPES, MF_E_NOTACCEPTING, MF_E_TRANSFORM_NEED_MORE_INPUT,
            MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
            MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_MT_YUV_MATRIX,
            MF_SA_MINIMUM_OUTPUT_SAMPLE_COUNT, MFCreateMediaType, MFCreateMemoryBuffer,
            MFCreateSample, MFMediaType_Video, MFT_MESSAGE_COMMAND_FLUSH,
            MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
            MFT_MESSAGE_SET_D3D_MANAGER, MFVideoArea, MFVideoFormat_NV12,
            MFVideoTransferMatrix_BT601, MFVideoTransferMatrix_BT709,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{Error, Interface as _, Result},
};

use super::{
    card::{Card, use_media},
    media,
    surface::{CardPicture, Colours, Surface},
};
use crate::{CodecError, Decoder, DecoderOutput, Part, Profile, Size, annex_b};

/// How many pictures can be waiting to be shown while the decoder goes on.
const WAITING: u32 = 10;
/// The size that a decoder begins with.
const FIRST: Size = Size::new(1920, 1080);
/// From this height on, a picture that does not say what its colours are has those of high
/// definition.
const HIGH_DEFINITION: u32 = 720;

/// Whether the card decodes it, and Windows has what makes it do so.
pub(super) fn is_there(card: &Card, profile: Profile) -> bool {
    let on_card = match profile {
        Profile::Hevc => D3D11_DECODER_PROFILE_HEVC_VLD_MAIN,
        Profile::High | Profile::ConstrainedBaseline => D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
    };
    if use_media().is_err() || create(profile).is_err() {
        return false;
    }
    // SAFETY: both live until the call returns.
    unsafe {
        card.video
            .CheckVideoDecoderFormat(&raw const on_card, DXGI_FORMAT_NV12)
    }
    .is_ok_and(bool::from)
}

/// The decoder of Windows. That of H.265 is an extension, which most computers have.
fn create(profile: Profile) -> Result<IMFTransform> {
    if profile == Profile::Hevc {
        return media::decoder_of(profile);
    }
    // SAFETY: what is given lives until the call returns.
    unsafe { CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER) }
}

/// The decoder of Windows, on the graphics card.
pub(super) struct CardDecoder {
    profile: Profile,
    session: Option<Session>,
}

impl CardDecoder {
    pub(super) const fn new(profile: Profile) -> Self {
        Self {
            profile,
            session: None,
        }
    }
}

impl Decoder for CardDecoder {
    fn name(&self) -> String {
        "Media Foundation".into()
    }

    fn is_hardware(&self) -> bool {
        true
    }

    fn start(&mut self, output: Arc<dyn DecoderOutput>) -> std::result::Result<(), CodecError> {
        self.stop();
        let session = Session::open(self.profile, output)
            .map_err(|error| CodecError::Failed(error.to_string()))?;
        self.session = Some(session);
        Ok(())
    }

    fn decode(
        &mut self,
        bytes: &[u8],
        rtp: u32,
        is_key: bool,
    ) -> std::result::Result<(), CodecError> {
        let session = self
            .session
            .as_mut()
            .ok_or(CodecError::Unsupported("to decode before it started"))?;
        if session.needs_key && !is_key {
            return Err(CodecError::Broken);
        }

        session.needs_key = false;
        session.decode(bytes, rtp).map_err(|error| {
            session.needs_key = true;
            if session.card.is_gone() {
                return CodecError::Failed(error.to_string());
            }
            tracing::debug!(%error, "a picture cannot be decoded");
            CodecError::Broken
        })
    }

    fn stop(&mut self) {
        self.session = None;
    }
}

struct Session {
    profile: Profile,
    card: Arc<Card>,
    codec: IMFTransform,
    output: Arc<dyn DecoderOutput>,
    /// Which part of a picture is meant to be seen, and in which colours.
    part: Part,
    colours: Colours,
    needs_key: bool,
    /// The time of the last picture that went in.
    rtp: u32,
    /// How many went in. The decoder wants a time for each.
    count: i64,
}

// SAFETY: the decoder can be used from every thread, one after the other, and `&mut self` of
// everything that uses it makes sure of that.
unsafe impl Send for Session {}

/// What a decoder made, kept so that it writes nothing else to the same place.
#[expect(dead_code, reason = "only kept")]
struct Kept(IMFSample);

// SAFETY: it is only counted, which every thread can do.
unsafe impl Send for Kept {}
// SAFETY: see above.
unsafe impl Sync for Kept {}

impl Session {
    fn open(profile: Profile, output: Arc<dyn DecoderOutput>) -> Result<Self> {
        use_media()?;
        let card = Card::get()?;
        // SAFETY: everything that is given lives until the calls return. The manager is kept by
        // the decoder, which counts it.
        let codec = unsafe {
            let codec = create(profile)?;
            // Otherwise it waits for pictures that never come before it gives one.
            codec.GetAttributes()?.SetUINT32(&MF_LOW_LATENCY, 1)?;
            codec.ProcessMessage(
                MFT_MESSAGE_SET_D3D_MANAGER,
                card.manager()?.as_raw() as usize,
            )?;
            codec
                .GetOutputStreamAttributes(0)?
                .SetUINT32(&MF_SA_MINIMUM_OUTPUT_SAMPLE_COUNT, WAITING)?;

            let given = MFCreateMediaType()?;
            given.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            given.SetGUID(&MF_MT_SUBTYPE, &media::format(profile))?;
            if profile == Profile::Hevc {
                // It wants to know one, and says so itself when the first picture has another.
                given.SetUINT64(&MF_MT_FRAME_SIZE, media::pair(FIRST.width, FIRST.height))?;
            }
            codec.SetInputType(0, &given, 0)?;
            codec
        };
        let mut session = Self {
            profile,
            card,
            codec,
            output,
            part: Part::all(Size::default()),
            colours: Colours::Bt601,
            needs_key: true,
            rtp: 0,
            count: 0,
        };
        session.choose_output()?;
        // SAFETY: they take nothing.
        unsafe {
            let codec = &session.codec;
            codec.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            codec.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        Ok(session)
    }

    /// Asks for the format that the card shows, in the size that the pictures have now.
    fn choose_output(&mut self) -> Result<()> {
        for index in 0.. {
            // SAFETY: they take only numbers and a type it gave itself.
            let kind = unsafe { self.codec.GetOutputAvailableType(0, index)? };
            if unsafe { kind.GetGUID(&MF_MT_SUBTYPE)? } == MFVideoFormat_NV12 {
                self.part = visible(&kind)?;
                self.colours = colours(&kind, self.part.size);
                return unsafe { self.codec.SetOutputType(0, &kind, 0) };
            }
        }
        Err(MF_E_NO_MORE_TYPES.into())
    }

    fn decode(&mut self, bytes: &[u8], rtp: u32) -> Result<()> {
        let sample = self.sample(bytes)?;
        self.rtp = rtp;
        self.count += 1;

        // SAFETY: the sample is counted for as long as the decoder needs it.
        let mut given = unsafe { self.codec.ProcessInput(0, &sample, 0) };
        if given
            .as_ref()
            .is_err_and(|error| error.code() == MF_E_NOTACCEPTING)
        {
            self.take_all()?;
            // SAFETY: see above.
            given = unsafe { self.codec.ProcessInput(0, &sample, 0) };
        }
        given?;
        self.take_all()
    }

    fn sample(&self, bytes: &[u8]) -> Result<IMFSample> {
        // The decoder of Windows holds a picture back until it sees where it ends.
        let parts = [
            annex_b::without_begin(self.profile, bytes),
            annex_b::end(self.profile),
        ];
        let whole = parts.concat();
        let length = u32::try_from(whole.len()).map_err(|_| Error::empty())?;
        let mut start = ptr::null_mut();
        // SAFETY: a locked buffer has room for as much as it was made with, until it is
        // unlocked, and nobody else has it yet.
        unsafe {
            let buffer = MFCreateMemoryBuffer(length)?;
            buffer.Lock(&raw mut start, None, None)?;
            slice::from_raw_parts_mut(start, whole.len()).copy_from_slice(&whole);
            buffer.Unlock()?;
            buffer.SetCurrentLength(length)?;

            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(self.count)?;
            sample.SetSampleDuration(1)?;
            Ok(sample)
        }
    }

    fn take_all(&mut self) -> Result<()> {
        loop {
            match media::take_output(&self.codec, None) {
                Ok(Some(sample)) => self.deliver(sample)?,
                Ok(None) => return Ok(()),
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    self.choose_output()?;
                }
                Err(error) => return Err(error),
            }
        }
    }

    fn deliver(&self, sample: IMFSample) -> Result<()> {
        // SAFETY: the places live until the calls return, and what is asked for is what the
        // place is for.
        let (texture, slice, size) = unsafe {
            let buffer: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
            let mut texture = None::<ID3D11Texture2D>;
            buffer.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast())?;
            let texture = texture.ok_or_else(Error::empty)?;
            let mut about = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&raw mut about);
            let size = Size::new(about.Width, about.Height);
            (texture, buffer.GetSubresourceIndex()?, size)
        };

        let surface = Surface {
            texture,
            slice,
            colours: self.colours,
            size,
        };
        let card = Arc::clone(&self.card);
        let picture = CardPicture::new(card, surface, self.part, Arc::new(Kept(sample)));
        // Every picture comes out before the next one goes in.
        self.output.decoded(Arc::new(picture), self.rtp);
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: it takes nothing. What fails here is gone anyway.
        let _ = unsafe { self.codec.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0) };
    }
}

/// Codecs work with whole blocks. This is what of them belongs to the picture.
fn visible(kind: &IMFMediaType) -> Result<Part> {
    let mut area = MFVideoArea::default();
    // SAFETY: the place is of the type that this key has, and lives until the call returns.
    let known = unsafe {
        let bytes =
            slice::from_raw_parts_mut((&raw mut area).cast::<u8>(), size_of::<MFVideoArea>());
        kind.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None)
    };
    if known.is_ok() {
        let side = |value: i32| value.max(0).cast_unsigned();
        return Ok(Part {
            x: side(area.OffsetX.value.into()),
            y: side(area.OffsetY.value.into()),
            size: Size::new(side(area.Area.cx), side(area.Area.cy)),
        });
    }

    // SAFETY: it takes only a key.
    let size = unsafe { kind.GetUINT64(&MF_MT_FRAME_SIZE)? };
    let low = |value: u64| u32::try_from(value & u64::from(u32::MAX)).unwrap_or_default();
    Ok(Part::all(Size::new(low(size >> 32), low(size))))
}

fn colours(kind: &IMFMediaType, size: Size) -> Colours {
    // SAFETY: it takes only a key.
    let matrix = unsafe { kind.GetUINT32(&MF_MT_YUV_MATRIX) }.unwrap_or_default();
    let is_high = if matrix == MFVideoTransferMatrix_BT601.0.cast_unsigned() {
        false
    } else {
        matrix == MFVideoTransferMatrix_BT709.0.cast_unsigned() || size.height >= HIGH_DEFINITION
    };
    if is_high {
        Colours::Bt709
    } else {
        Colours::Bt601
    }
}
