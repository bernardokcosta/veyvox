//! Cameras, through `AVFoundation`.

mod formats;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_av_foundation::{
    AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureOutput, AVCaptureSession,
    AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::kCVPixelBufferPixelFormatTypeKey;
use objc2_foundation::{NSDictionary, NSNumber, NSObject, NSObjectProtocol, NSString};

use super::{newest::Newest, permission, picture::FORMAT, problem::problem};
use crate::{
    CameraDevice, Part, Picture as _, Plan, Problem,
    capture::Cadence,
    screen::See,
    worker::{Wake, Work},
};

/// How long a camera may give nothing. Some need seconds to wake up.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often to look whether it is still there.
const LOOK: Duration = Duration::from_millis(500);

/// All cameras. Nobody is asked: what they are called is no secret.
pub(crate) fn cameras() -> Result<Vec<CameraDevice>, Problem> {
    let video = permission::video()?;
    autoreleasepool(|_| {
        #[expect(unsafe_code, reason = "calls to macOS")]
        #[expect(
            deprecated,
            reason = "its successor wants the kinds of cameras, and has a name for those that \
                      are plugged in only since macOS 14"
        )]
        // SAFETY: the constant is one the method takes, and the rest only reads.
        let all = unsafe {
            let devices = AVCaptureDevice::devicesWithMediaType(video).to_vec();
            devices
                .into_iter()
                .map(|device| CameraDevice {
                    id: device.uniqueID().to_string(),
                    name: device.localizedName().to_string(),
                })
                .collect()
        };
        Ok(all)
    })
}

/// Captures until it is told to stop or the camera is gone.
pub(crate) fn capture_camera(
    id: Option<&str>,
    plan: Plan,
    work: &Arc<Work>,
    opened: &mut dyn FnMut(),
    see: See,
) -> Result<(), Problem> {
    permission::camera()?;
    let newest = Newest::new(work);
    let camera = autoreleasepool(|_| Camera::start(id, plan, Arc::clone(&newest)))?;
    camera.run(plan, work, opened, see)
}

define_class!(
    // SAFETY: an `NSObject` has no rules for those that are made from it, and this has no
    // `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "VeyvoxCameraOutput"]
    #[ivars = Arc<Newest>]
    struct Output;

    // SAFETY: there is nothing to keep to.
    unsafe impl NSObjectProtocol for Output {}

    // SAFETY: the method takes what the protocol says.
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Output {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn output(&self, _: &AVCaptureOutput, sample: &CMSampleBuffer, _: &AVCaptureConnection) {
            self.ivars().put(sample);
        }
    }
);

impl Output {
    fn new(newest: Arc<Newest>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(newest);
        #[expect(unsafe_code, reason = "how an object is made")]
        // SAFETY: that is how an `NSObject` begins.
        unsafe {
            msg_send![super(this), init]
        }
    }
}

/// A camera that is on. It is off when this is dropped.
struct Camera {
    device: Retained<AVCaptureDevice>,
    session: Retained<AVCaptureSession>,
    newest: Arc<Newest>,
    // The session does not say that it keeps these.
    _delegate: Retained<Output>,
    _queue: DispatchRetained<DispatchQueue>,
}

impl Camera {
    fn start(id: Option<&str>, plan: Plan, newest: Arc<Newest>) -> Result<Self, Problem> {
        let device = find(id)?;
        let delegate = Output::new(Arc::clone(&newest));
        let queue = DispatchQueue::new("app.veyvox.camera", None);
        #[expect(unsafe_code, reason = "calls to macOS")]
        // SAFETY: what they take was made for each other, and the session is asked before it
        // gets anything. The delegate is called on the queue and what it has can be used from
        // every thread.
        let session = unsafe {
            let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device)
                .map_err(|error| problem(&error))?;
            let output = AVCaptureVideoDataOutput::new();
            output.setVideoSettings(Some(&settings()));
            output.setSampleBufferDelegate_queue(
                Some(ProtocolObject::from_ref(&*delegate)),
                Some(&queue),
            );

            let session = AVCaptureSession::new();
            if !session.canAddInput(&input) || !session.canAddOutput(&output) {
                tracing::warn!("a camera does not fit into a session");
                return Err(Problem::Failed);
            }
            session.addInput(&input);
            session.addOutput(&output);

            // A session changes how the camera runs when it starts, unless the camera is held.
            device
                .lockForConfiguration()
                .map_err(|error| problem(&error))?;
            if let Some(best) = formats::best(&device, plan) {
                device.setActiveFormat(&best.format);
                device.setActiveVideoMinFrameDuration(best.pause);
            }
            session.startRunning();
            device.unlockForConfiguration();
            session
        };
        Ok(Self {
            device,
            session,
            newest,
            _delegate: delegate,
            _queue: queue,
        })
    }

    fn run(
        &self,
        mut plan: Plan,
        work: &Work,
        opened: &mut dyn FnMut(),
        mut see: See,
    ) -> Result<(), Problem> {
        let mut cadence = Cadence::new(plan);
        let (mut last, mut looked) = (Instant::now(), Instant::now());
        loop {
            match work.wait(looked + LOOK) {
                Wake::Stop => return Ok(()),
                Wake::Closed => return Err(Problem::Missing),
                // The camera goes on as it is, and what it gives becomes smaller or fewer.
                Wake::Plan(other) => {
                    plan = other;
                    cadence.set(plan);
                }
                Wake::Picture | Wake::Time => {}
            }

            let now = Instant::now();
            if let Some(picture) = self.newest.take() {
                last = now;
                if cadence.is_due(now) {
                    cadence.changed(now);
                    let own = picture.size();
                    see(picture.part(Part::all(own), plan.size_of(own)), now);
                }
                opened();
            }
            if now >= looked + LOOK {
                looked = now;
                self.look(last)?;
            }
        }
    }

    /// Whether it still works. Nobody tells if it does not.
    fn look(&self, last: Instant) -> Result<(), Problem> {
        #[expect(unsafe_code, reason = "calls to macOS")]
        // SAFETY: they only read what the objects have.
        let (is_there, is_running) =
            unsafe { (self.device.isConnected(), self.session.isRunning()) };
        if !is_there {
            return Err(Problem::Missing);
        }
        if !is_running || last.elapsed() > PATIENCE {
            tracing::warn!(is_running, "a camera gives no pictures");
            return Err(Problem::Failed);
        }
        Ok(())
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: it returns when the camera is off, and does nothing if it was already.
        unsafe {
            self.session.stopRunning();
        }
    }
}

fn find(id: Option<&str>) -> Result<Retained<AVCaptureDevice>, Problem> {
    let video = permission::video()?;
    #[expect(unsafe_code, reason = "calls to macOS")]
    // SAFETY: the constant is one the method takes, and an id may be of no camera.
    let found = unsafe {
        match id {
            Some(id) => AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(id)),
            None => AVCaptureDevice::defaultDeviceWithMediaType(video),
        }
    };
    found.ok_or(Problem::Missing)
}

/// How the pixels should be. The size stays that of the camera.
fn settings() -> Retained<NSDictionary<NSString, objc2::runtime::AnyObject>> {
    #[expect(unsafe_code, reason = "a constant of macOS")]
    // SAFETY: Core Video has it since there are cameras.
    let format: &NSString = unsafe { kCVPixelBufferPixelFormatTypeKey }.as_ref();
    NSDictionary::from_slices(&[format], &[NSNumber::new_u32(FORMAT).as_ref()])
}
