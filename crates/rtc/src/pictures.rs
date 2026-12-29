//! Pictures that go into a call and come out of it.

use std::{any::Any, sync::Arc};

use cxx::{SharedPtr, UniquePtr};
use libwebrtc::{
    media_stream_track::MediaStreamTrack,
    peer_connection_factory::{PeerConnectionFactory, native::PeerConnectionFactoryExt as _},
    video_frame::{I420Buffer, VideoFrame, VideoRotation},
    video_source::{VideoResolution, native::NativeVideoSource},
    video_track::RtcVideoTrack,
};
#[cfg(target_os = "macos")]
use veyvox_video::BufferPicture;
use veyvox_video::{
    MemoryPicture, Part, Picture, Planes, PlanesMut, Size, Unreadable, copy_planes,
};
use webrtc_sys::{
    external_codec as external,
    video_frame::ffi as frame_ffi,
    video_frame_buffer::ffi::{self as buffer_ffi, VideoFrameBuffer},
    video_track::{self as sys, ffi},
};

/// A picture of ours that WebRTC carries.
pub(crate) struct Carried(pub(crate) Arc<dyn Picture>);

impl external::Picture for Carried {
    fn width(&self) -> u32 {
        self.0.size().width
    }

    fn height(&self) -> u32 {
        self.0.size().height
    }

    fn write_i420(
        &self,
        y: &mut [u8],
        u: &mut [u8],
        v: &mut [u8],
        y_stride: usize,
        uv_stride: usize,
    ) -> bool {
        let planes = PlanesMut {
            y,
            u,
            v,
            y_stride,
            uv_stride,
        };
        self.0.write_to(planes).is_ok()
    }

    fn crop_and_scale(
        self: Arc<Self>,
        (x, y): (u32, u32),
        (width, height): (u32, u32),
        scaled: (u32, u32),
    ) -> Arc<dyn external::Picture> {
        let part = Part {
            x,
            y,
            size: Size::new(width, height),
        };
        let size = Size::new(scaled.0, scaled.1);
        Arc::new(Self(Arc::clone(&self.0).part(part, size)))
    }

    fn as_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync> {
        self
    }
}

/// The picture of ours that WebRTC gives back.
pub(crate) fn uncarried(picture: Arc<dyn external::Picture>) -> Option<Arc<dyn Picture>> {
    let carried = picture.as_any().downcast::<Carried>().ok()?;
    Some(Arc::clone(&carried.0))
}

/// A picture in the memory of WebRTC. It does not change any more.
pub(crate) struct Lent(UniquePtr<buffer_ffi::I420Buffer>);

#[expect(unsafe_code, reason = "the bindings leave it to who uses them")]
// SAFETY: a buffer that is not written to can be read from every thread, and its counter is
// atomic.
unsafe impl Send for Lent {}
#[expect(unsafe_code, reason = "the bindings leave it to who uses them")]
// SAFETY: see above.
unsafe impl Sync for Lent {}

impl Lent {
    pub(crate) fn new(buffer: UniquePtr<buffer_ffi::I420Buffer>) -> Option<Self> {
        (!buffer.is_null()).then_some(Self(buffer))
    }

    fn whole(&self) -> (Size, Planes<'_>) {
        #[expect(unsafe_code, reason = "C++ casts and pointers")]
        // SAFETY: each cast goes to a base class of what it gets, and the planes live as long
        // as the buffer, with as many bytes as the strides and heights say.
        unsafe {
            let light = &*buffer_ffi::i420_to_yuv8(&raw const *self.0);
            let yuv = &*buffer_ffi::yuv8_to_yuv(light);
            let base = &*buffer_ffi::yuv_to_vfb(yuv);

            let size = Size::new(base.width(), base.height());
            let (y_stride, uv_stride) = (yuv.stride_y() as usize, yuv.stride_u() as usize);
            let colour = uv_stride * yuv.chroma_height() as usize;
            let planes = Planes {
                y: std::slice::from_raw_parts(light.data_y(), y_stride * size.height as usize),
                u: std::slice::from_raw_parts(light.data_u(), colour),
                v: std::slice::from_raw_parts(light.data_v(), colour),
                y_stride,
                uv_stride,
            };
            (size, planes)
        }
    }
}

impl Picture for Lent {
    fn size(&self) -> Size {
        self.whole().0
    }

    fn planes(&self) -> Option<Planes<'_>> {
        Some(self.whole().1)
    }

    fn write_to(&self, planes: PlanesMut<'_>) -> Result<(), Unreadable> {
        let (size, own) = self.whole();
        copy_planes(own, planes, size);
        Ok(())
    }

    fn part(self: Arc<Self>, part: Part, size: Size) -> Arc<dyn Picture> {
        let (own_size, planes) = self.whole();
        if part == Part::all(own_size) && size == own_size {
            return self;
        }
        let mut smaller = veyvox_video::MemoryPicture::new(size);
        veyvox_video::scale(planes, part, smaller.planes_mut(), size);
        Arc::new(smaller)
    }

    fn as_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync> {
        self
    }
}

/// What matters in pictures when there is not room for everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hint {
    /// Nothing is known.
    #[default]
    None,
    /// How it moves.
    Movement,
    /// What is written in it.
    Text,
}

/// A way into the call for pictures.
#[derive(Clone)]
pub struct PictureFeed {
    source: NativeVideoSource,
    track: RtcVideoTrack,
}

/// What WebRTC is told of a picture before there is one.
const NO_PICTURE: VideoResolution = VideoResolution {
    width: 16,
    height: 16,
};

impl PictureFeed {
    pub(crate) fn new(factory: &PeerConnectionFactory, name: &str, is_screen: bool) -> Self {
        let source = NativeVideoSource::new_silent(NO_PICTURE, is_screen);
        Self {
            track: factory.create_video_track(name, source.clone()),
            source,
        }
    }

    pub(crate) fn track(&self) -> MediaStreamTrack {
        MediaStreamTrack::Video(self.track.clone())
    }

    /// Says what matters in what follows.
    pub fn set_hint(&self, hint: Hint) {
        #[expect(unsafe_code, reason = "a cast in C++")]
        // SAFETY: the type says that it is a track with pictures.
        let track = unsafe { ffi::media_to_video(self.track.sys_handle()) };
        track.set_content_hint(match hint {
            Hint::None => ffi::ContentHint::None,
            Hint::Movement => ffi::ContentHint::Fluid,
            Hint::Text => ffi::ContentHint::Text,
        });
    }

    /// The next picture, captured at this time in microseconds of any clock that only goes
    /// forward. It is left out if more come than can be encoded.
    pub fn push(&self, picture: &Arc<dyn Picture>, captured_us: i64) {
        // WebRTC scales what is in memory faster than anything here.
        if let Some(planes) = picture.planes() {
            self.push_planes(planes, picture.size(), captured_us);
            return;
        }
        if let Some(buffer) = buffer_of(picture) {
            self.source.capture_buffer(&buffer, captured_us);
            return;
        }

        let copy = MemoryPicture::copy_of(&**picture);
        if let Some(planes) = copy.as_ref().ok().and_then(MemoryPicture::planes) {
            self.push_planes(planes, picture.size(), captured_us);
        } else {
            tracing::debug!(?copy, "a picture cannot be sent");
        }
    }

    fn push_planes(&self, planes: Planes<'_>, size: Size, captured_us: i64) {
        self.source.capture_frame(&VideoFrame {
            rotation: VideoRotation::VideoRotation0,
            timestamp_us: captured_us,
            frame_metadata: None,
            buffer: copied(planes, size),
        });
    }
}

/// The picture where it is, for encoders that take it from there.
#[cfg(not(target_os = "macos"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "on macOS not every picture can be"
)]
fn buffer_of(picture: &Arc<dyn Picture>) -> Option<UniquePtr<VideoFrameBuffer>> {
    let carried = Arc::new(Carried(Arc::clone(picture)));
    Some(external::buffer_of(carried))
}

/// The picture where it is, for `VideoToolbox`. The encoder WebRTC has for it takes every
/// buffer that is not in memory for one of the system, so it may never see another one.
#[cfg(target_os = "macos")]
fn buffer_of(picture: &Arc<dyn Picture>) -> Option<UniquePtr<VideoFrameBuffer>> {
    let picture = Arc::clone(picture).as_any();
    let buffer = picture.downcast::<BufferPicture>().ok()?.hand_out()?;
    #[expect(unsafe_code, reason = "a pointer of C")]
    // SAFETY: it is a buffer of the system, and this takes over the reference.
    let buffer =
        unsafe { buffer_ffi::new_native_buffer_from_platform_image_buffer(buffer.as_ptr().cast()) };
    Some(buffer)
}

fn copied(planes: Planes<'_>, size: Size) -> I420Buffer {
    let mut buffer = I420Buffer::new(size.width, size.height);
    let (y_stride, uv_stride, _) = buffer.strides();
    let (y, u, v) = buffer.data_mut();
    let own = PlanesMut {
        y,
        u,
        v,
        y_stride: y_stride as usize,
        uv_stride: uv_stride as usize,
    };
    copy_planes(planes, own, size);
    buffer
}

/// Gets the pictures of somebody.
pub trait PictureSink: Send + Sync {
    /// The next one, to be shown now. Called from a thread of WebRTC, which must not wait.
    fn picture(&self, picture: Arc<dyn Picture>);
}

struct Eye(Arc<dyn PictureSink>);

impl sys::VideoSink for Eye {
    fn on_frame(&self, frame: UniquePtr<frame_ffi::VideoFrame>) {
        #[expect(unsafe_code, reason = "a pointer of C++")]
        // SAFETY: a frame always has a buffer, which counts who uses it.
        let buffer = unsafe { frame.video_frame_buffer() };
        if let Some(picture) = picture_in(&buffer) {
            self.0.picture(picture);
        }
    }

    fn on_discarded_frame(&self) {}

    fn on_constraints_changed(&self, _constraints: ffi::VideoTrackSourceConstraints) {}
}

pub(crate) fn picture_in(buffer: &VideoFrameBuffer) -> Option<Arc<dyn Picture>> {
    if let Some(picture) = external::picture_of(buffer) {
        return uncarried(picture);
    }
    #[expect(unsafe_code, reason = "a pointer of C++")]
    // SAFETY: every buffer that is not one of ours can be converted.
    let memory = unsafe { buffer.to_i420() };
    Some(Arc::new(Lent::new(memory)?))
}

/// Looks at a track for as long as it is kept.
pub(crate) struct Looking {
    track: SharedPtr<ffi::VideoTrack>,
    sink: SharedPtr<ffi::NativeVideoSink>,
}

impl Looking {
    pub(crate) fn new(track: &RtcVideoTrack, sink: Arc<dyn PictureSink>) -> Self {
        #[expect(unsafe_code, reason = "a cast in C++")]
        // SAFETY: the type says that it is a track with pictures.
        let track = unsafe { ffi::media_to_video(track.sys_handle()) };
        let eye = Box::new(sys::VideoSinkWrapper::new(Arc::new(Eye(sink))));
        let sink = ffi::new_native_video_sink(eye);
        track.add_sink(&sink);
        Self { track, sink }
    }
}

impl Drop for Looking {
    fn drop(&mut self) {
        self.track.remove_sink(&self.sink);
    }
}
