//! Captures screens and windows with `ScreenCaptureKit`.

use std::{
    sync::{Arc, mpsc::channel},
    time::{Duration, Instant},
};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::{
    AnyThread, DefinedClass, available, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::ProtocolObject,
};
use objc2_core_graphics::kCGColorSpaceSRGB;
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::kCVImageBufferYCbCrMatrix_ITU_R_601_4;
use objc2_foundation::{NSError, NSObject, NSObjectProtocol};
use objc2_screen_capture_kit::{
    SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput, SCStreamOutputType,
};

use super::{
    content::Content,
    newest::Newest,
    permission,
    picture::FORMAT,
    place::Place,
    problem::{answer, answer_until, problem},
};
use crate::{
    Part, Picture, Plan, Problem, ScreenSetup, Size,
    live::{self, Live},
    screen::See,
    worker::Work,
};

/// How many pictures the system has room for. Encoders keep some for a while, and without a
/// free one it leaves out what comes.
const PICTURES: isize = 6;
/// How long the end may take.
const END: Duration = Duration::from_secs(2);

/// Captures until it is told to stop or what it captures is gone.
///
/// A screen with a high range is brought into the usual one by the system, which is what
/// `ScreenCaptureKit` does unless it is told otherwise: there is nothing to choose.
pub(crate) fn capture_screen(
    setup: &ScreenSetup,
    work: &Arc<Work>,
    opened: &mut dyn FnMut(),
    see: See,
) -> Result<(), Problem> {
    let place = setup.source.as_deref().and_then(Place::parse);
    let place = place.ok_or(Problem::Missing)?;
    let newest = Newest::new(work);
    let mut capture = autoreleasepool(|_| {
        permission::screen()?;
        Capture::start(place, setup.plan, Arc::clone(&newest))
    })?;
    live::run(&mut capture, setup.plan, work, opened, see)
        .map_err(|problem| newest.problem().unwrap_or(problem))
}

define_class!(
    // SAFETY: an `NSObject` has no rules for those that are made from it, and this has no
    // `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "VeyvoxScreenOutput"]
    #[ivars = Arc<Newest>]
    struct Output;

    // SAFETY: there is nothing to keep to.
    unsafe impl NSObjectProtocol for Output {}

    // SAFETY: the method takes what the protocol says.
    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::Screen {
                self.ivars().put(sample);
            }
        }
    }

    // SAFETY: the method takes what the protocol says.
    unsafe impl SCStreamDelegate for Output {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _: &SCStream, error: &NSError) {
            self.ivars().end(problem(error));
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

struct Capture {
    place: Place,
    /// How large what is captured is.
    whole: Size,
    plan: Plan,
    stream: Retained<SCStream>,
    newest: Arc<Newest>,
    // The stream does not say that it keeps these.
    _output: Retained<Output>,
    _queue: DispatchRetained<DispatchQueue>,
}

impl Capture {
    fn start(place: Place, plan: Plan, newest: Arc<Newest>) -> Result<Self, Problem> {
        let whole = place.size().ok_or(Problem::Missing)?;
        // A window that is hidden at the moment can be captured too.
        let filter = Content::get(false)?.filter(place).ok_or(Problem::Missing)?;
        let configuration = moving(place, whole, plan);
        let output = Output::new(Arc::clone(&newest));
        let queue = DispatchQueue::new("app.veyvox.screen", None);
        let (tell, answers) = channel();
        let started = RcBlock::new(move |error: *mut NSError| {
            let _ = tell.send(told(error));
        });

        #[expect(unsafe_code, reason = "calls to macOS")]
        // SAFETY: what they take was made for each other. The output is called on the queue of
        // the stream and what it has can be used from every thread, as can a sender.
        let stream = unsafe {
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter,
                &configuration,
                Some(ProtocolObject::from_ref(&*output)),
            );
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*output),
                    SCStreamOutputType::Screen,
                    Some(&queue),
                )
                .map_err(|error| problem(&error))?;
            stream.startCaptureWithCompletionHandler(Some(&started));
            stream
        };
        let capture = Self {
            place,
            whole,
            plan,
            stream,
            newest,
            _output: output,
            _queue: queue,
        };
        answer(&answers)??;
        Ok(capture)
    }

    /// Lets the system give what is wanted now.
    fn follow(&mut self, whole: Size, plan: Plan) {
        if (whole, plan) == (self.whole, self.plan) {
            return;
        }

        (self.whole, self.plan) = (whole, plan);
        let configuration = moving(self.place, whole, plan);
        // It goes on as before if it fails: `told` has written down why.
        let changed = RcBlock::new(|error: *mut NSError| {
            let _ = told(error);
        });
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: the block has nothing.
        unsafe {
            self.stream
                .updateConfiguration_completionHandler(&configuration, Some(&changed));
        }
    }
}

/// What the system says at the end of something.
fn told(error: *mut NSError) -> Result<(), Problem> {
    #[expect(unsafe_code, reason = "what a block gets")]
    // SAFETY: if there is one, it lives until the block returns.
    let error = unsafe { error.as_ref() };
    error.map_or(Ok(()), |error| Err(problem(error)))
}

impl Live for Capture {
    const IS_ASKED: bool = false;

    fn take(&mut self, plan: Plan) -> Result<Option<Arc<dyn Picture>>, Problem> {
        autoreleasepool(|_| self.follow(self.whole, plan));
        // Those that come before the system follows have another shape or size.
        Ok(self.newest.take().map(|picture| {
            let own = picture.size();
            picture.part(Part::all(own), plan.size_of(own))
        }))
    }

    /// Nobody tells when a window is closed or changes its size.
    fn is_gone(&mut self) -> bool {
        autoreleasepool(|_| {
            let Some(whole) = self.place.size() else {
                return true;
            };
            self.follow(whole, self.plan);
            false
        })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let (tell, answers) = channel();
        let stopped = RcBlock::new(move |_: *mut NSError| {
            let _ = tell.send(());
        });
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: all the block has is a sender. One that did not start says so, and no more.
        unsafe {
            self.stream.stopCaptureWithCompletionHandler(Some(&stopped));
        }
        if answer_until(&answers, Instant::now() + END).is_none() {
            tracing::warn!("a capture does not end");
        }
    }
}

/// How a stream captures a place that is so large.
fn moving(place: Place, whole: Size, plan: Plan) -> Retained<SCStreamConfiguration> {
    let configuration = still(place, plan.size_of(whole));
    let rate = i32::try_from(plan.rate.max(1)).unwrap_or(i32::MAX);
    #[expect(unsafe_code, reason = "calls to macOS")]
    // SAFETY: they set numbers, and texts that are constants of the system.
    unsafe {
        configuration.setMinimumFrameInterval(CMTime::new(1, rate));
        configuration.setPixelFormat(FORMAT);
        // What pictures in memory mean, so that a copy has nothing to change.
        configuration.setColorMatrix(kCVImageBufferYCbCrMatrix_ITU_R_601_4);
        configuration.setQueueDepth(PICTURES);
        configuration.setShowsCursor(true);
    }
    configuration
}

/// How one picture of a place is taken.
pub(super) fn still(place: Place, size: Size) -> Retained<SCStreamConfiguration> {
    #[expect(unsafe_code, reason = "calls to macOS")]
    // SAFETY: as above. What is newer than the rest is asked for only where it is.
    unsafe {
        let configuration = SCStreamConfiguration::new();
        configuration.setWidth(size.width as usize);
        configuration.setHeight(size.height as usize);
        configuration.setShowsCursor(false);
        // Screens have more colours than those who watch are told about.
        configuration.setColorSpaceName(kCGColorSpaceSRGB);
        if matches!(place, Place::Window(_)) && available!(macos = 14.0) {
            configuration.setIgnoreShadowsSingleWindow(true);
        }
        configuration
    }
}
