//! What the computer plays, without one program.

use std::{
    mem::ManuallyDrop,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, E_FAIL},
        Media::Audio::{
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
            AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
            ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation, IAudioClient,
            PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        },
        System::{
            Com::{
                BLOB,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                },
            },
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, IUnknown, Interface, Result},
};

use super::{
    Preferred,
    callbacks::completion,
    capture::Packets,
    client::{Client, Format, floats, initialize},
    event::{Event, wait},
    problem, use_com,
};
use crate::{
    PIECE_TIME, Problem, RATE,
    loopback::{HearAll, ProcessId},
    together::Together,
    worker::{Ending, Stop, Stream},
};

/// See `capture`.
const ROOM: u32 = 100;
/// How long Windows may take to open it. It answers within a few milliseconds.
const PATIENCE: Duration = Duration::from_secs(5);
const CHANNELS: u16 = 2;

pub(super) struct Everything {
    without: ProcessId,
    hear: HearAll,
}

impl Everything {
    pub(super) fn new(without: ProcessId, hear: HearAll) -> Self {
        Self { without, hear }
    }

    fn work(&mut self, audio: IAudioClient, stop: &Stop, opened: &mut dyn FnMut()) -> Result<()> {
        let _preferred = Preferred::new();
        let (sound, other) = (Event::new()?, Event::new()?);
        // It has no format of its own, and Windows makes any.
        initialize(
            &audio,
            &Format::Own(floats(CHANNELS, RATE)),
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            ROOM,
            &sound,
        )?;
        let client = Client {
            audio,
            channels: CHANNELS,
            rate: RATE,
        };
        let packets = Packets::of(&client)?;
        let _running = client.start()?;
        let wake = Arc::clone(&other);
        let _waking = stop.waking(move || wake.set());
        opened();

        // While nothing plays there is nothing, so silence comes from here.
        let mut together = Together::new(Instant::now());
        together.add((), Instant::now());
        while wait([&*other, &*sound], PIECE_TIME)? != Some(0) {
            let now = Instant::now();
            while packets.next(&mut |samples, _| {
                together.push(&(), samples.iter().copied(), now);
            })? {}
            while let Some(piece) = together.next(now) {
                (self.hear)(&piece);
            }
        }
        Ok(())
    }
}

impl Stream for Everything {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        let audio = match activate(self.without) {
            Ok(audio) => audio,
            Err(error) if error.code() == E_ACCESSDENIED => return Ending::Lost(Problem::Denied),
            Err(error) => {
                // Older than the Windows 10 of 2020. There is no better way to ask.
                tracing::info!(%error, "one program cannot be left out");
                return Ending::Lost(Problem::Unsupported);
            }
        };
        match self.work(audio, stop, opened) {
            Ok(()) => Ending::Stopped,
            Err(error) => Ending::Lost(problem(&error)),
        }
    }
}

/// Opens what all programs play, except one and those it started.
fn activate(without: ProcessId) -> Result<IAudioClient> {
    use_com();
    let mut parameters = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: without.0,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    // It would free the parameters, which are here.
    let parameters = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        #[expect(clippy::cast_possible_truncation, reason = "a small struct")]
                        cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: (&raw mut parameters).cast(),
                    },
                },
            }),
        },
    });
    let (tell, told) = mpsc::channel();
    let handler = completion(tell);
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: Windows copies the parameters before the call returns, and holds the handler
    // itself.
    let operation = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&raw const *parameters),
            &handler,
        )
    }?;

    told.recv_timeout(PATIENCE).map_err(|_| E_FAIL)?;
    result(&operation)?.cast()
}

fn result(operation: &IActivateAudioInterfaceAsyncOperation) -> Result<IUnknown> {
    let mut code = HRESULT::default();
    let mut found = None;
    #[expect(unsafe_code, reason = "a call to Windows")]
    // SAFETY: Both are written before the call returns.
    unsafe { operation.GetActivateResult(&raw mut code, &raw mut found) }?;
    code.ok()?;
    found.ok_or_else(|| E_FAIL.into())
}
