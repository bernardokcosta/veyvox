//! [`veyvox_voice`] on the thread of the sound of a browser.
//!
//! `crates/web/page/voice.js` runs it: that thread has nothing but numbers and memory, so
//! neither has this. It writes samples to where [`samples`] says, calls [`process`], and
//! reads the changed ones at the same place.
#![expect(
    unsafe_code,
    reason = "a script calls these by their names, and there are no others like them"
)]

use std::{cell::RefCell, time::Duration};

use veyvox_voice::{Deep, Flow, QUIETEST, Setup};

/// The most samples at a time. A browser gives 128.
const MOST: usize = 4096;
/// The others hear a voice.
const IS_VOICE: u32 = 1;
/// There is a new [`level`].
const HAS_LEVEL: u32 = 2;
/// The level is one of a voice, whether or not somebody hears it.
const IS_VOICE_LEVEL: u32 = 4;

struct State {
    flow: Flow,
    samples: Box<[f32]>,
    level: f32,
    /// Filled by the script, until it is learned.
    model: Vec<u8>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        flow: Flow::new(setup(0, 100, f32::NAN, 0)),
        samples: vec![0.0; MOST].into(),
        level: QUIETEST,
        model: Vec::new(),
    });
}

fn setup(isolates: u32, volume: u32, gate: f32, is_silenced: u32) -> Setup {
    Setup {
        isolates: isolates != 0,
        volume: u16::try_from(volume).unwrap_or(u16::MAX),
        gate: gate.is_finite().then_some(gate),
        is_silenced: is_silenced != 0,
    }
}

/// Where samples go, and where they are afterwards. It never moves.
#[unsafe(no_mangle)]
pub extern "C" fn samples() -> *mut f32 {
    STATE.with_borrow_mut(|state| state.samples.as_mut_ptr())
}

/// Says what to do from the next samples on. Without a gate it is no number.
#[unsafe(no_mangle)]
pub extern "C" fn set(isolates: u32, volume: u32, gate: f32, is_silenced: u32) {
    STATE.with_borrow_mut(|state| state.flow.set(setup(isolates, volume, gate, is_silenced)));
}

/// Where the model of the better filter goes, which is so long.
#[unsafe(no_mangle)]
pub extern "C" fn model(length: usize) -> *mut u8 {
    STATE.with_borrow_mut(|state| {
        state.model = vec![0; length];
        state.model.as_mut_ptr()
    })
}

/// Uses what was written there from now on, and says whether that is a model.
#[unsafe(no_mangle)]
pub extern "C" fn learn() -> u32 {
    STATE.with_borrow_mut(|state| {
        let deep = Deep::new(&std::mem::take(&mut state.model));
        deep.map_or(0, |deep| {
            state.flow.learn(deep);
            1
        })
    })
}

/// Says how many milliseconds it took to change so many samples. Nothing here knows the time.
#[unsafe(no_mangle)]
pub extern "C" fn took(milliseconds: f32, count: usize) {
    if let Ok(time) = Duration::try_from_secs_f32(milliseconds / 1000.0) {
        STATE.with_borrow_mut(|state| state.flow.took(time, count));
    }
}

/// Changes so many samples, and says with bits what was in them.
#[unsafe(no_mangle)]
pub extern "C" fn process(count: usize) -> u32 {
    STATE.with_borrow_mut(|state| {
        let count = count.min(MOST);
        let heard = state.flow.process(&mut state.samples[..count]);
        let mut said = if heard.is_voice { IS_VOICE } else { 0 };
        if let Some(level) = heard.level {
            state.level = level.decibels;
            said |= HAS_LEVEL;
            if level.is_voice {
                said |= IS_VOICE_LEVEL;
            }
        }
        said
    })
}

/// How loud it was the last time that [`process`] said there is a new level, in dBFS.
#[unsafe(no_mangle)]
pub extern "C" fn level() -> f32 {
    STATE.with_borrow(|state| state.level)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a script would do with 128 samples of the same number.
    fn hear(sample: f32) -> (f32, u32) {
        STATE.with_borrow_mut(|state| state.samples[..128].fill(sample));
        let said = process(128);
        (STATE.with_borrow(|state| state.samples[127]), said)
    }

    #[test]
    fn a_voice_is_changed_where_it_is_and_what_was_in_it_is_said() {
        set(0, 100, -30.0, 0);
        let mut last = (0.0, 0);
        let mut levels = 0;
        for _ in 0..40 {
            last = hear(0.1);
            levels += u32::from(last.1 & HAS_LEVEL != 0);
        }

        assert_eq!((last.0, last.1 & IS_VOICE), (0.1, IS_VOICE));
        assert_eq!(levels, 3);
        assert!((level() + 20.0).abs() < 0.5, "{}", level());

        set(0, 100, -30.0, 1);
        assert_eq!(hear(0.1), (0.0, 0));
    }

    #[test]
    fn a_file_that_is_no_model_changes_nothing() {
        model(3);
        assert_eq!(learn(), 0);
        set(0, 100, f32::NAN, 0);
        assert_eq!(hear(0.1).0, 0.1);
    }

    #[test]
    fn learns_the_model_that_was_written() {
        let file = veyvox_voice::MODEL;
        model(file.len());
        STATE.with_borrow_mut(|state| state.model.copy_from_slice(file));
        assert_eq!(learn(), 1);
        took(f32::NAN, 128);
        took(0.5, 128);
        assert!(STATE.with_borrow(|state| state.model.is_empty()));
    }

    #[test]
    fn more_samples_than_there_is_room_for_are_left_alone() {
        assert_eq!(process(usize::MAX) & IS_VOICE, 0);
    }
}
