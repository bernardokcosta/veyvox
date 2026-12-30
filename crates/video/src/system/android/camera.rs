//! Cameras.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use ndk::media::image_reader::{Image, ImageFormat};
use veyvox_java::{CameraMode, CameraOpened, Opening, Permission, Question, Told, bridge};

use super::{
    problem,
    reader::{Opened, Reader, failed},
};
use crate::{
    CameraDevice, Part, Picture as _, Plan, Problem, Size,
    camera::{Mode, best_mode},
    capture::Cadence,
    screen::See,
    upright::{Plane, Turn, picture},
    worker::{Wake, Work},
};

/// How long a camera may give nothing.
const PATIENCE: Duration = Duration::from_secs(5);

fn all() -> Result<Vec<veyvox_java::Camera>, Problem> {
    bridge::ask(&Question::Cameras).ok_or(Problem::Failed)
}

pub(crate) fn cameras() -> Result<Vec<CameraDevice>, Problem> {
    let each = all()?.into_iter().map(|camera| CameraDevice {
        id: camera.id,
        name: camera.name,
    });
    Ok(each.collect())
}

/// Captures until it is told to stop or the camera is gone.
pub(crate) fn capture_camera(
    device: Option<&str>,
    plan: Plan,
    work: &Arc<Work>,
    opened: &mut dyn FnMut(),
    mut see: See,
) -> Result<(), Problem> {
    let is_allowed = bridge::ask(&Question::Allow {
        permission: Permission::Camera,
    });
    if is_allowed != Some(true) {
        return Err(Problem::Denied);
    }
    let mut cameras = all()?.into_iter();
    let camera = cameras
        .find(|camera| device.is_none_or(|device| camera.id == device))
        .ok_or(Problem::Missing)?;
    let mode = mode(&camera.modes, plan).ok_or(Problem::Failed)?;
    tracing::debug!(?mode, "a mode of the camera");

    let size = Size::new(mode.width, mode.height);
    let reader = Reader::new(size, ImageFormat::YUV_420_888, work)?;
    let camera_is_open = Opened::next();
    let _lost = camera_is_open.follow(work);
    let turn = Arc::new(AtomicU32::new(0));
    let _turning = bridge::listen({
        let (own, turn) = (camera_is_open.0, Arc::clone(&turn));
        move |told| {
            if let Told::CameraTurned { ticket, degrees } = told
                && *ticket == own
            {
                turn.store(*degrees, Ordering::Relaxed);
            }
        }
    });
    let opening = bridge::ask_onto::<Opening<CameraOpened>>(
        &Question::OpenCamera {
            ticket: camera_is_open.0,
            id: &camera.id,
            mode,
        },
        &reader.canvas()?,
    );
    match opening.ok_or(Problem::Failed)? {
        Opening::Open(about) => turn.store(about.degrees, Ordering::Relaxed),
        Opening::Refused(refusal) => return Err(problem(refusal)),
    }

    let (mut plan, mut cadence) = (plan, Cadence::new(plan));
    let mut last = Instant::now();
    loop {
        match work.wait(last + PATIENCE) {
            Wake::Stop => return Ok(()),
            Wake::Closed => return Err(Problem::Missing),
            Wake::Time => {
                tracing::warn!("a camera gives no picture");
                return Err(Problem::Failed);
            }
            Wake::Plan(other) => {
                plan = other;
                cadence.set(plan);
            }
            Wake::Picture => {}
        }
        let Some(image) = reader.newest()? else {
            continue;
        };
        let now = Instant::now();
        last = now;
        if !cadence.is_due(now) {
            continue;
        }

        cadence.changed(now);
        let upright = upright(&image, Turn::of(turn.load(Ordering::Relaxed)))?;
        // The camera has it back before anything longer is done.
        drop(image);
        let whole = upright.size();
        let picture = Arc::new(upright).part(Part::all(whole), plan.size_of(whole));
        see(picture, now);
        opened();
    }
}

/// The mode that fits best. What is wanted has the shape of a screen that lies; a camera is
/// always built like that, whichever way the phone is held.
fn mode(modes: &[CameraMode], plan: Plan) -> Option<CameraMode> {
    let known: Vec<_> = modes
        .iter()
        .map(|mode| Mode {
            size: Size::new(mode.width, mode.height),
            rate: mode.rate.into(),
            is_compressed: false,
        })
        .collect();
    modes.get(best_mode(&known, plan)?).copied()
}

fn upright(image: &Image, turn: Turn) -> Result<crate::MemoryPicture, Problem> {
    let pixels = |side: i32| u32::try_from(side).unwrap_or(0);
    let size = Size::new(
        pixels(image.width().map_err(failed)?),
        pixels(image.height().map_err(failed)?),
    );
    let plane = |index| {
        let length = |length: i32| usize::try_from(length).unwrap_or(0).max(1);
        Ok::<_, Problem>(Plane {
            bytes: image.plane_data(index).map_err(failed)?,
            stride: length(image.plane_row_stride(index).map_err(failed)?),
            step: length(image.plane_pixel_stride(index).map_err(failed)?),
        })
    };
    let planes = [plane(0)?, plane(1)?, plane(2)?];
    Ok(picture(planes, size.even(), turn))
}
