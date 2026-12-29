//! What the computer plays, without one program.

use std::{
    sync::{Arc, mpsc::RecvTimeoutError},
    time::{Duration, Instant},
};

use objc2_core_audio::{
    AudioObjectID, kAudioHardwarePropertyProcessObjectList, kAudioProcessPropertyPID,
};
use parking_lot::Mutex;

use super::{
    Sign, Signs,
    device::{INPUT, Side},
    object::{GLOBAL, Listener, Refused, SYSTEM, list, one},
    problem,
    tap::{Functions, Tap},
};
use crate::{
    PIECE, Problem, ProcessId,
    intake::Intake,
    loopback::HearAll,
    processes::is_within,
    together::Together,
    worker::{Ending, Stop, Stream},
};

/// How often to give away what came: the thread of the device only leaves it here.
const TAKE_EVERY: Duration = Duration::from_millis(5);
/// How long a new device may take until it has a format.
const PATIENCE: Duration = Duration::from_secs(1);

pub(super) struct Everything {
    without: ProcessId,
    hear: HearAll,
}

impl Everything {
    pub(super) fn new(without: ProcessId, hear: HearAll) -> Self {
        Self { without, hear }
    }

    fn work(
        &mut self,
        functions: Functions,
        stop: &Stop,
        opened: &mut dyn FnMut(),
    ) -> Result<Ending, Refused> {
        let signs = Signs::new();
        // Before the programs are looked at, or a new one in between would be missed.
        let _programs = Listener::new(
            SYSTEM,
            kAudioHardwarePropertyProcessObjectList,
            GLOBAL,
            signs.teller(Sign::Changed),
        )?;
        let without = programs_of(self.without)?;
        let tap = Tap::new(functions, &without)?;
        let side = side_of(&tap, stop)?;
        let together = Arc::new(Mutex::new(Together::new(Instant::now())));
        together.lock().add((), Instant::now());

        let into = Arc::clone(&together);
        let mut intake = Intake::<{ 2 * PIECE }>::new(side.channels, side.rate);
        let mut samples = Vec::new();
        let _running = side.run(move |mut moment| {
            moment.buffers.read(side.channels.into(), &mut samples);
            let now = Instant::now();
            intake.push(&samples, Duration::ZERO, &mut |piece, _| {
                into.lock().push(&(), *piece, now);
            });
        })?;
        let _waking = signs.until(stop);
        opened();

        loop {
            match signs.told.recv_timeout(TAKE_EVERY) {
                Ok(Sign::Stop) => return Ok(Ending::Stopped),
                // Most programs that begin or end are not ours.
                Ok(Sign::Changed) if programs_of(self.without)? != without => {
                    return Ok(Ending::Changed);
                }
                Ok(Sign::Changed) | Err(RecvTimeoutError::Timeout) => {}
                Ok(Sign::Gone) | Err(RecvTimeoutError::Disconnected) => {
                    return Ok(Ending::Lost(Problem::Failed));
                }
            }
            loop {
                // Not in the condition: it would be locked while the piece is given away.
                let next = together.lock().next(Instant::now());
                let Some(piece) = next else {
                    break;
                };
                (self.hear)(&piece);
            }
        }
    }
}

impl Stream for Everything {
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
        let Some(functions) = Functions::find() else {
            return Ending::Lost(Problem::Unsupported);
        };
        self.work(functions, stop, opened)
            .unwrap_or_else(|error| Ending::Lost(problem(error)))
    }
}

/// Waits until the device of a tap has a format, which it does not have at once.
fn side_of(tap: &Tap, stop: &Stop) -> Result<Side, Refused> {
    let until = Instant::now() + PATIENCE;
    loop {
        match Side::of(tap.device, INPUT) {
            Err(_) if Instant::now() < until && !stop.is_wanted() => {
                stop.pause(Duration::from_millis(10));
            }
            result => return result,
        }
    }
}

/// The numbers Core Audio has for a program and all it started, in order.
fn programs_of(tree: ProcessId) -> Result<Vec<AudioObjectID>, Refused> {
    let mut programs = list(SYSTEM, kAudioHardwarePropertyProcessObjectList, GLOBAL)?;
    programs.retain(|program| {
        // One that just ended has no number any more.
        one(*program, kAudioProcessPropertyPID, GLOBAL)
            .is_ok_and(|process| is_within(ProcessId(process), tree, parent))
    });
    programs.sort_unstable();
    Ok(programs)
}

/// The program that started another one, if that still runs.
fn parent(process: ProcessId) -> Option<ProcessId> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = libc::c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    let process = libc::c_int::try_from(process.0).ok()?;
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: It writes at most as many bytes as it is told there are, and says how many. If
    // it wrote all, all is there.
    unsafe {
        let written = libc::proc_pidinfo(
            process,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        );
        (written == size).then(|| ProcessId(info.assume_init_ref().pbi_ppid))
    }
}
