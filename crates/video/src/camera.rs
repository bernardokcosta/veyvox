//! Cameras.

use std::{sync::Arc, time::Instant};

use crate::{Picture, Plan, Problem, Size, screen::See, system, worker::Worker};

/// A camera that can be chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraDevice {
    /// Which one. Stays the same while it is plugged in, and mostly after that.
    pub id: String,
    /// What it is called.
    pub name: String,
}

/// All cameras, in the order of the system.
///
/// # Errors
///
/// If the system does not tell.
pub fn cameras() -> Result<Vec<CameraDevice>, Problem> {
    system::cameras()
}

/// An open camera. It is closed when this is dropped.
#[derive(Debug)]
pub struct Camera(Worker);

impl Camera {
    /// Opens a camera, or the first one, and returns with its first picture. If it ends by
    /// itself, `ended` learns why.
    ///
    /// # Errors
    ///
    /// If it cannot be opened. `ended` is not called then.
    pub fn open(
        device: Option<&str>,
        plan: Plan,
        see: impl FnMut(Arc<dyn Picture>, Instant) + Send + 'static,
        ended: impl FnOnce(Problem) + Send + 'static,
    ) -> Result<Self, Problem> {
        let device = device.map(str::to_owned);
        let see: See = Box::new(see);
        Worker::open("camera", plan, ended, move |work, opened| {
            system::capture_camera(device.as_deref(), plan, work, opened, see)
        })
        .map(Self)
    }

    /// Makes the next pictures smaller, or fewer. For larger ones it has to be opened again.
    pub fn set(&self, plan: Plan) {
        self.0.set(plan);
    }
}

/// Something a camera can do by itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mode {
    pub(crate) size: Size,
    /// Pictures per second.
    pub(crate) rate: f64,
    /// Whether each picture has to be decoded first.
    pub(crate) is_compressed: bool,
}

/// How large a picture is asked for where nothing says so.
const USUAL: Size = Size::new(1280, 720);
/// Cameras say 29.97 where they mean 30.
const CLOSE: f64 = 1.0;

/// The mode that gives what is wanted with the least work: large and fast enough, and not
/// more than that. Its place in the list.
pub(crate) fn best_mode(modes: &[Mode], plan: Plan) -> Option<usize> {
    let wanted = plan.most.unwrap_or(USUAL);
    let rate = f64::from(plan.rate);
    let missing = |mode: &Mode| {
        let slow = (rate - mode.rate - CLOSE).max(0.0) / rate.max(1.0);
        let pixels = |size: Size| f64::from(size.width) * f64::from(size.height);
        let is_small = mode.size.width < wanted.width || mode.size.height < wanted.height;
        let small = if is_small {
            (1.0 - pixels(mode.size) / pixels(wanted)).max(0.01)
        } else {
            0.0
        };
        slow + small
    };
    let spare = |mode: &Mode| {
        f64::from(mode.size.width) * f64::from(mode.size.height) * mode.rate.max(rate)
    };
    let order = |one: &Mode, other: &Mode| {
        missing(one)
            .total_cmp(&missing(other))
            .then(spare(one).total_cmp(&spare(other)))
            .then(one.is_compressed.cmp(&other.is_compressed))
    };
    let indexed = modes.iter().enumerate();
    indexed
        .min_by(|(_, one), (_, other)| order(one, other))
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn mode(width: u32, height: u32, rate: f64, is_compressed: bool) -> Mode {
        Mode {
            size: Size::new(width, height),
            rate,
            is_compressed,
        }
    }

    /// What an ordinary camera can do: large pictures only compressed or slowly.
    fn modes() -> [Mode; 6] {
        [
            mode(640, 480, 30.0, false),
            mode(1280, 720, 10.0, false),
            mode(1280, 720, 30.0, true),
            mode(1920, 1080, 5.0, false),
            mode(1920, 1080, 29.97, true),
            mode(640, 480, 30.0, true),
        ]
    }

    #[rstest]
    #[case::exactly((1280, 720), 30, 2)]
    #[case::nearly((1920, 1080), 30, 4)]
    #[case::without_decoding((640, 480), 30, 0)]
    #[case::the_next_larger((960, 540), 30, 2)]
    #[case::the_largest_there_is((3840, 2160), 30, 4)]
    #[case::as_fast_as_there_is((1280, 720), 60, 2)]
    fn a_camera_does_what_is_wanted_and_not_more(
        #[case] (width, height): (u32, u32),
        #[case] rate: u32,
        #[case] expected: usize,
    ) {
        let plan = Plan {
            most: Some(Size::new(width, height)),
            rate,
        };
        assert_eq!(best_mode(&modes(), plan), Some(expected));
    }

    #[test]
    fn a_camera_without_modes_has_no_best() {
        let plan = Plan {
            most: None,
            rate: 30,
        };
        assert_eq!(best_mode(&[], plan), None);
    }
}
