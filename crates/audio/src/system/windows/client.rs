//! Opens a device.

use windows::Win32::{
    Media::{
        Audio::{
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_NOPERSIST,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AudioCategory_Other, AudioClientProperties,
            EDataFlow, IAudioClient, IAudioClient2, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
        },
        KernelStreaming::WAVE_FORMAT_EXTENSIBLE,
        Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT},
    },
    System::Com::{CLSCTX_ALL, CoTaskMemFree},
};
use windows::core::{Interface, Result};

use super::{UNITS, devices::device, event::Event};
use crate::RATE;

/// A device that is open but does not run yet.
pub(super) struct Client {
    pub(super) audio: IAudioClient,
    pub(super) channels: u16,
    pub(super) rate: u32,
}

impl Client {
    /// Opens a device with its own format, with room for so many milliseconds. It sets the
    /// event whenever it has or wants sound.
    pub(super) fn open(
        flow: EDataFlow,
        id: Option<&str>,
        room: u32,
        event: &Event,
    ) -> Result<Self> {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: Nothing is given that has to live on.
        let audio: IAudioClient = unsafe { device(flow, id)?.Activate(CLSCTX_ALL, None) }?;
        is_no_call(&audio);

        let mut format = Format::of(&audio)?;
        let mut flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_NOPERSIST;
        if !format.is_float() {
            // Every shared device has float today, but nothing promises it.
            format = Format::Own(floats(2, RATE));
            flags |= AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        }
        initialize(&audio, &format, flags, room, event)?;

        let WAVEFORMATEX {
            nChannels: channels,
            nSamplesPerSec: rate,
            ..
        } = format.basic();
        Ok(Self {
            audio,
            channels,
            rate,
        })
    }

    /// How many frames fit into the device.
    pub(super) fn room(&self) -> Result<u32> {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It takes nothing.
        unsafe {
            self.audio.GetBufferSize()
        }
    }

    /// Lets it run until what is returned is gone.
    pub(super) fn start(&self) -> Result<Running<'_>> {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It takes nothing.
        unsafe { self.audio.Start() }?;
        Ok(Running(&self.audio))
    }
}

/// A device that runs.
pub(super) struct Running<'a>(&'a IAudioClient);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It takes nothing.
        let result = unsafe { self.0.Stop() };
        if let Err(error) = result {
            // One that was unplugged cannot be stopped.
            tracing::debug!(%error, "a device did not stop");
        }
    }
}

/// Sets how a device is used, and what it tells when it has or wants sound.
pub(super) fn initialize(
    audio: &IAudioClient,
    format: &Format,
    flags: u32,
    room: u32,
    event: &Event,
) -> Result<()> {
    let room = i64::from(room) * (UNITS / 1000).cast_signed();
    #[expect(unsafe_code, reason = "calls to Windows")]
    // SAFETY: The format lives longer than the call, and says how long it is. The event is
    // open for as long as the thread works, and the client is gone before.
    unsafe {
        audio.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            flags,
            room,
            0,
            format.pointer(),
            None,
        )?;
        audio.SetEventHandle(event.handle())
    }
}

/// Says that a stream is nothing special, so that Windows leaves everything else as loud as
/// it is.
fn is_no_call(audio: &IAudioClient) {
    let properties = AudioClientProperties {
        #[expect(clippy::cast_possible_truncation, reason = "a small struct")]
        cbSize: size_of::<AudioClientProperties>() as u32,
        eCategory: AudioCategory_Other,
        ..Default::default()
    };
    #[expect(unsafe_code, reason = "a call to Windows")]
    let result = audio
        .cast::<IAudioClient2>()
        // SAFETY: The properties live longer than the call and say how long they are.
        .and_then(|audio| unsafe { audio.SetClientProperties(&raw const properties) });
    if let Err(error) = result {
        tracing::debug!(%error, "a device does not take a category");
    }
}

/// How sound looks in memory.
pub(super) enum Format {
    /// Of a device. Windows allocated it.
    Device(*mut WAVEFORMATEX),
    Own(WAVEFORMATEX),
}

/// Numbers of 32 bits, all channels of a moment after each other.
pub(super) fn floats(channels: u16, rate: u32) -> WAVEFORMATEX {
    const BYTES: u16 = 4;
    WAVEFORMATEX {
        #[expect(clippy::cast_possible_truncation, reason = "it is 3")]
        wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
        nChannels: channels,
        nSamplesPerSec: rate,
        nAvgBytesPerSec: rate * u32::from(channels * BYTES),
        nBlockAlign: channels * BYTES,
        wBitsPerSample: 8 * BYTES,
        cbSize: 0,
    }
}

impl Format {
    fn of(audio: &IAudioClient) -> Result<Self> {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: It takes nothing.
        let format = unsafe { audio.GetMixFormat() }?;
        Ok(Self::Device(format))
    }

    fn pointer(&self) -> *const WAVEFORMATEX {
        match self {
            Self::Device(format) => *format,
            Self::Own(format) => format,
        }
    }

    fn basic(&self) -> WAVEFORMATEX {
        #[expect(unsafe_code, reason = "Windows gives a pointer")]
        // SAFETY: Windows wrote it and only this frees it. It need not be aligned.
        unsafe {
            self.pointer().read_unaligned()
        }
    }

    fn is_float(&self) -> bool {
        const BITS: u16 = 32;
        let basic = self.basic();
        if basic.wBitsPerSample != BITS {
            return false;
        }

        let more = size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>();
        match u32::from(basic.wFormatTag) {
            WAVE_FORMAT_IEEE_FLOAT => true,
            WAVE_FORMAT_EXTENSIBLE if usize::from(basic.cbSize) >= more => {
                #[expect(unsafe_code, reason = "Windows gives a pointer")]
                // SAFETY: The tag and the size say that the longer form is there.
                let format = unsafe {
                    self.pointer()
                        .cast::<WAVEFORMATEXTENSIBLE>()
                        .read_unaligned()
                };
                let kind = format.SubFormat;
                kind == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
            }
            _ => false,
        }
    }
}

impl Drop for Format {
    fn drop(&mut self) {
        if let Self::Device(format) = self {
            #[expect(unsafe_code, reason = "a call to Windows")]
            // SAFETY: Windows gave it to be freed by whoever gets it.
            unsafe {
                CoTaskMemFree(Some(format.cast()));
            }
        }
    }
}
