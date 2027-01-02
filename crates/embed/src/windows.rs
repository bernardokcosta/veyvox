//! What Windows has to be asked for.

use windows::Win32::{
    Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput},
    Media::timeBeginPeriod,
    System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetProcessInformation,
    },
};

/// How exact clocks are from then on, in milliseconds.
const EXACT: u32 = 1;

/// Has this process woken up when it wants to. Otherwise Windows does it every 15.6 ms, and
/// less often for a program without a window, as it has nothing to show.
#[expect(unsafe_code, reason = "two calls to Windows")]
pub(crate) fn be_exact() {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION
            | PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    #[expect(clippy::cast_possible_truncation, reason = "it is three numbers")]
    let size = size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32;
    // Without it games only feel slower. Older versions of Windows do not know the first one.
    // SAFETY: the state lives until the call returns, and its size is right.
    let _ = unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const state).cast(),
            size,
        )
    };
    // SAFETY: it takes only a number. It ends with the process.
    let _ = unsafe { timeBeginPeriod(EXACT) };
}

/// The screen that is waited for.
#[derive(Default)]
pub(crate) struct Screen {
    /// Which it is, and how it is waited for if that is possible.
    found: Option<(u64, Option<IDXGIOutput>)>,
}

impl Screen {
    /// Waits until this screen shows the next picture. `false` if it cannot be waited for.
    pub(crate) fn wait(&mut self, screen: u64) -> bool {
        if self
            .found
            .as_ref()
            .is_none_or(|(known, _)| *known != screen)
        {
            self.found = Some((screen, find(screen)));
        }
        let Some((_, Some(output))) = &self.found else {
            return false;
        };
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: it takes nothing.
        let is_shown = unsafe { output.WaitForVBlank() }.is_ok();
        if !is_shown {
            // It is looked for again when the window is somewhere else.
            self.found = Some((screen, None));
        }
        is_shown
    }
}

/// The screen that the whole system knows by this number, whichever card it is on.
#[expect(unsafe_code, reason = "calls to Windows")]
fn find(screen: u64) -> Option<IDXGIOutput> {
    // SAFETY: nothing but numbers goes in, and what comes out belongs to us.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..)
            .map_while(|card| factory.EnumAdapters1(card).ok())
            .flat_map(|card| (0..).map_while(move |output| card.EnumOutputs(output).ok()))
            .find(|output| {
                let about = output.GetDesc();
                about.is_ok_and(|about| about.Monitor.0 as u64 == screen)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_that_is_not_there_is_not_waited_for() {
        assert!(!Screen::default().wait(u64::MAX));
    }
}
