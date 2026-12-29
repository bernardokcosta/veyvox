//! What a camera can do by itself.

use objc2::rc::Retained;
use objc2_av_foundation::{AVCaptureDevice, AVCaptureDeviceFormat};
use objc2_core_media::{CMTime, CMVideoFormatDescriptionGetDimensions};
use objc2_core_video::{
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, kCVPixelFormatType_422YpCbCr8,
    kCVPixelFormatType_422YpCbCr8_yuvs,
};

use crate::{
    Plan, Size,
    camera::{Mode, best_mode},
};

/// Pixels that come as they are. The rest is some kind of JPEG.
const PLAIN: [u32; 4] = [
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
    kCVPixelFormatType_422YpCbCr8,
    kCVPixelFormatType_422YpCbCr8_yuvs,
];

/// A way to run a camera.
pub(super) struct Format {
    pub(super) format: Retained<AVCaptureDeviceFormat>,
    /// The time from one picture to the next. The camera takes only those it names itself.
    pub(super) pause: CMTime,
}

/// The best way for a plan. `None` leaves it to the camera.
pub(super) fn best(device: &AVCaptureDevice, plan: Plan) -> Option<Format> {
    let (modes, mut formats): (Vec<Mode>, Vec<Format>) = all(device).into_iter().unzip();
    best_mode(&modes, plan).map(|index| formats.swap_remove(index))
}

fn all(device: &AVCaptureDevice) -> Vec<(Mode, Format)> {
    #[expect(unsafe_code, reason = "calls to macOS")]
    // SAFETY: they only read what the objects have, and formats of cameras describe pictures.
    unsafe {
        let formats = device.formats();
        let of_format = |format: Retained<AVCaptureDeviceFormat>| {
            let about = format.formatDescription();
            let size = CMVideoFormatDescriptionGetDimensions(&about);
            let pixels = |side: i32| u32::try_from(side).unwrap_or(0);
            let size = Size::new(pixels(size.width), pixels(size.height));
            let is_compressed = !PLAIN.contains(&about.media_sub_type());
            let rates = format.videoSupportedFrameRateRanges();
            rates.to_vec().into_iter().map(move |range| {
                let mode = Mode {
                    size,
                    rate: range.maxFrameRate(),
                    is_compressed,
                };
                let format = Format {
                    format: format.clone(),
                    pause: range.minFrameDuration(),
                };
                (mode, format)
            })
        };
        formats.to_vec().into_iter().flat_map(of_format).collect()
    }
}
