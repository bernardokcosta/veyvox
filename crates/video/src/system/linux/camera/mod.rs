//! Cameras, through V4L2.

#[expect(unsafe_code, reason = "questions to the kernel")]
mod device;
mod frames;
mod modes;

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};

use super::memory::Shared;
use crate::{
    CameraDevice, Part, Picture as _, Plan, Problem, Size,
    camera::best_mode,
    capture::Cadence,
    screen::See,
    worker::{Wake, Work},
};
use device::{BROKEN, Device};
use frames::Layout;
use modes::Offer;

const DEVICES: &str = "/dev";
/// Names that stay when a camera is plugged in again.
const LASTING: &str = "/dev/v4l/by-id";

/// How many pictures the camera has room for while one is read.
const PICTURES: u32 = 4;
/// How long a camera may give nothing. Some need seconds to wake up.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often to look whether the camera is still wanted.
const LOOK: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 50_000_000,
};
/// What the kernel says of numbers that go from 0 to 255.
const FULL_RANGE: u32 = 1;

/// All cameras.
pub(crate) fn cameras() -> Result<Vec<CameraDevice>, Problem> {
    let mut all = Vec::new();
    let mut is_denied = false;
    for path in devices() {
        match Device::open(&path) {
            Ok(device) => {
                let name = device.name().filter(|_| is_usable(&device));
                all.extend(name.map(|name| CameraDevice {
                    id: id(&path),
                    name,
                }));
            }
            Err(error) => is_denied |= problem(&error) == Problem::Denied,
        }
    }
    if all.is_empty() && is_denied {
        return Err(Problem::Denied);
    }
    Ok(all)
}

/// Whether this can read anything it gives. Some devices of a camera only say how the light
/// is.
fn is_usable(device: &Device) -> bool {
    let formats = device.formats();
    formats
        .into_iter()
        .any(|one| frames::Kind::of(one).is_some())
}

/// All that may be cameras, in the order they were found.
fn devices() -> Vec<PathBuf> {
    let number = |path: &Path| -> Option<u32> {
        path.file_name()?
            .to_str()?
            .strip_prefix("video")?
            .parse()
            .ok()
    };
    let mut found: Vec<(u32, PathBuf)> = entries(DEVICES)
        .filter_map(|path| Some((number(&path)?, path)))
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, path)| path).collect()
}

fn entries(of: &str) -> impl Iterator<Item = PathBuf> {
    let entries = fs::read_dir(of).into_iter().flatten();
    entries.filter_map(|entry| Some(entry.ok()?.path()))
}

fn id(path: &Path) -> String {
    let lasting = entries(LASTING).find(|link| fs::canonicalize(link).is_ok_and(|to| to == path));
    let path = lasting.as_deref().unwrap_or(path);
    path.to_string_lossy().into_owned()
}

fn problem(error: &io::Error) -> Problem {
    let problem = match Errno::from_io_error(error) {
        Some(Errno::ACCESS | Errno::PERM) => Problem::Denied,
        Some(Errno::NODEV | Errno::NOENT | Errno::NXIO) => Problem::Missing,
        // The last one is for two cameras that share a cable that is too slow for both.
        Some(Errno::BUSY | Errno::NOSPC) => Problem::Busy,
        _ => Problem::Failed,
    };
    tracing::debug!(%error, ?problem, "a camera failed");
    problem
}

/// Captures until it is told to stop or the camera is gone.
pub(crate) fn capture_camera(
    device: Option<&str>,
    plan: Plan,
    work: &Arc<Work>,
    opened: &mut dyn FnMut(),
    see: See,
) -> Result<(), Problem> {
    // Only what was found here is opened, whatever somebody wrote into the settings.
    let found = cameras()?;
    let chosen = found
        .iter()
        .find(|one| device.is_none_or(|device| one.id == device))
        .ok_or(Problem::Missing)?;
    let device = Device::open(Path::new(&chosen.id)).map_err(|error| problem(&error))?;
    let mut capture = Capture::open(device, plan, see)?;
    capture.work(work, opened)
}

struct Capture {
    device: Device,
    /// Memory that the camera writes to.
    pictures: Vec<Shared>,
    layout: Layout,
    plan: Plan,
    cadence: Cadence,
    see: See,
}

impl Capture {
    fn open(device: Device, plan: Plan, see: See) -> Result<Self, Problem> {
        let offers = modes::offers(&device);
        let known: Vec<_> = offers.iter().map(|offer| offer.mode).collect();
        let offer = best_mode(&known, plan).and_then(|index| offers.get(index));
        let offer = offer.ok_or_else(|| {
            tracing::warn!("a camera has no mode that can be read");
            Problem::Failed
        })?;
        tracing::debug!(?offer, "a mode of the camera");
        let opened = Self::begin(device, offer, plan, see);
        opened.map_err(|error| problem(&error))
    }

    /// Turns the camera on.
    fn begin(device: Device, offer: &Offer, plan: Plan, see: See) -> io::Result<Self> {
        let size = offer.mode.size;
        let format = device.set_format(offer.format, size.width, size.height)?;
        let size = Size::new(format.width, format.height);
        let is_known = format.format == offer.format && size == size.even();
        if !is_known {
            return Err(io::Error::other("the camera gives something else"));
        }
        if let Err(error) = device.set_pause(offer.pause) {
            tracing::debug!(%error, "the camera chooses how many pictures there are");
        }

        let mut pictures = Vec::new();
        for index in 0..device.request(PICTURES)? {
            let place = device.place(index)?;
            pictures.push(Shared::of(&device, place.offset, place.length as usize)?);
            device.give(index)?;
        }
        device.run(true)?;
        Ok(Self {
            device,
            pictures,
            layout: Layout {
                kind: offer.kind,
                size,
                stride: format.stride as usize,
                is_full: format.quantization == FULL_RANGE,
            },
            plan,
            cadence: Cadence::new(plan),
            see,
        })
    }

    fn work(&mut self, work: &Work, opened: &mut dyn FnMut()) -> Result<(), Problem> {
        let mut last = Instant::now();
        loop {
            match work.wait(Instant::now()) {
                Wake::Stop => return Ok(()),
                Wake::Closed => return Err(Problem::Missing),
                // The camera goes on as it is, and what it gives becomes smaller or fewer.
                Wake::Plan(plan) => {
                    self.plan = plan;
                    self.cadence.set(plan);
                }
                Wake::Picture | Wake::Time => {}
            }

            if self.is_ready().map_err(|error| problem(&error))? {
                if self.take().map_err(|error| problem(&error))? {
                    last = Instant::now();
                    opened();
                }
            } else if last.elapsed() > PATIENCE {
                tracing::warn!("a camera gives no pictures");
                return Err(Problem::Failed);
            }
        }
    }

    /// Waits a moment for a picture.
    fn is_ready(&self) -> io::Result<bool> {
        let mut wanted = [PollFd::new(&self.device, PollFlags::IN)];
        match poll(&mut wanted, Some(&LOOK)) {
            Ok(0) | Err(Errno::INTR) => Ok(false),
            Ok(_) => Ok(true),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether there was a picture.
    fn take(&mut self) -> io::Result<bool> {
        let Some(buffer) = self.device.take()? else {
            return Ok(false);
        };
        let now = Instant::now();
        let is_whole = buffer.flags & BROKEN == 0 && buffer.used > 0;
        let is_wanted = is_whole && self.cadence.is_due(now);
        let picture = self
            .pictures
            .get(buffer.index as usize)
            .filter(|_| is_wanted)
            .and_then(|memory| {
                let bytes = memory.bytes();
                self.layout
                    .read(&bytes[..bytes.len().min(buffer.used as usize)])
            });
        self.device.give(buffer.index)?;

        // One that is not wanted is still one: the camera works.
        let was_there = is_whole && (picture.is_some() || !is_wanted);
        if let Some(picture) = picture {
            self.cadence.changed(now);
            let (own, size) = (self.layout.size, self.plan.size_of(self.layout.size));
            (self.see)(Arc::new(picture).part(Part::all(own), size), now);
        }
        Ok(was_there)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // The light of the camera goes out with this.
        if let Err(error) = self.device.run(false) {
            tracing::debug!(%error, "a camera does not stop");
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::not_allowed(Errno::ACCESS, Problem::Denied)]
    #[case::pulled_out(Errno::NODEV, Problem::Missing)]
    #[case::used_by_another(Errno::BUSY, Problem::Busy)]
    #[case::no_room_on_the_cable(Errno::NOSPC, Problem::Busy)]
    #[case::anything_else(Errno::INVAL, Problem::Failed)]
    fn an_error_says_what_is_wrong(#[case] error: Errno, #[case] expected: Problem) {
        assert_eq!(problem(&error.into()), expected);
    }

    #[test]
    fn a_camera_that_is_not_there_cannot_be_opened() {
        let camera = crate::Camera::open(
            Some("/dev/null"),
            Plan {
                most: None,
                rate: 30,
            },
            |_, _| {},
            |_| {},
        );

        assert!(matches!(
            camera.err(),
            Some(Problem::Missing | Problem::Denied)
        ));
    }
}
