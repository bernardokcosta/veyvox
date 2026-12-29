//! Cameras, through Media Foundation.
//!
//! Their pictures are brought to the memory of the computer: they are small, WebRTC encodes
//! most of them there, and what compressed ones are made of is only read there.

use std::{
    slice,
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use windows::{
    Win32::{
        Foundation::E_ACCESSDENIED,
        Media::MediaFoundation::{
            IMF2DBuffer, IMFActivate, IMFMediaEvent, IMFMediaSource, IMFMediaType, IMFSample,
            IMFSourceReader, IMFSourceReaderCallback, IMFSourceReaderCallback_Impl,
            MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            MF_E_HW_MFT_FAILED_START_STREAMING, MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
            MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
            MF_MT_SUBTYPE, MF_MT_YUV_MATRIX, MF_SOURCE_READER_ASYNC_CALLBACK,
            MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
            MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MFCreateAttributes,
            MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFVideoFormat_H264,
            MFVideoFormat_MJPG, MFVideoFormat_NV12, MFVideoTransferMatrix_BT601,
        },
        System::Com::CoTaskMemFree,
    },
    core::{Error, HRESULT, Interface as _, Ref, Result, implement},
};

use super::{card::use_media, convert::separate, media};
use crate::{
    CameraDevice, MemoryPicture, Part, Picture, Plan, Problem, Size,
    camera::{Mode, best_mode},
    capture::Cadence,
    screen::See,
    worker::{Wake, Work},
};

const PICTURES: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
/// How long a camera may give nothing. Some need seconds to wake up.
const PATIENCE: Duration = Duration::from_secs(10);

/// All cameras.
pub(crate) fn cameras() -> std::result::Result<Vec<CameraDevice>, Problem> {
    let found = devices().map_err(|error| problem(&error))?;
    Ok(found
        .iter()
        .filter_map(|device| {
            Some(CameraDevice {
                id: id(device)?,
                name: media::text(device, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)?,
            })
        })
        .collect())
}

fn id(device: &IMFActivate) -> Option<String> {
    media::text(
        device,
        &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
    )
}

fn devices() -> Result<Vec<IMFActivate>> {
    use_media()?;
    let (mut attributes, mut list, mut count) = (None, std::ptr::null_mut(), 0);
    // SAFETY: the places live until the calls return. What the last one gives is a list of so
    // many, each counted once for us, in memory that is ours to free.
    unsafe {
        MFCreateAttributes(&raw mut attributes, 1)?;
        let attributes = attributes.ok_or_else(Error::empty)?;
        attributes.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        MFEnumDeviceSources(&attributes, &raw mut list, &raw mut count)?;
        if list.is_null() {
            return Ok(Vec::new());
        }
        let found = slice::from_raw_parts_mut(list, count as usize)
            .iter_mut()
            .filter_map(Option::take)
            .collect();
        CoTaskMemFree(Some(list.cast()));
        Ok(found)
    }
}

fn problem(error: &Error) -> Problem {
    let problem = match error.code() {
        E_ACCESSDENIED => Problem::Denied,
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED => Problem::Missing,
        MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED | MF_E_HW_MFT_FAILED_START_STREAMING => Problem::Busy,
        _ => Problem::Failed,
    };
    tracing::warn!(%error, ?problem, "a camera failed");
    problem
}

/// Captures until it is told to stop or the camera is gone.
pub(crate) fn capture_camera(
    device: Option<&str>,
    plan: Plan,
    work: &Arc<Work>,
    opened: &mut dyn FnMut(),
    see: See,
) -> std::result::Result<(), Problem> {
    let found = devices().map_err(|error| problem(&error))?;
    let chosen = found
        .iter()
        .find(|one| device.is_none_or(|device| id(one).as_deref() == Some(device)))
        .ok_or(Problem::Missing)?;
    // SAFETY: it takes nothing.
    let source = unsafe { chosen.ActivateObject::<IMFMediaSource>() };
    source
        .and_then(|source| Capture::open(source, plan, work, see))
        .map_err(|error| problem(&error))?
        .work(work, opened)
}

/// What came from the camera and nobody has taken yet.
#[derive(Default)]
struct Arrived {
    sample: Option<IMFSample>,
    failure: Option<Error>,
    is_over: bool,
}

struct Capture {
    source: IMFMediaSource,
    reader: IMFSourceReader,
    arrived: Arc<Mutex<Arrived>>,
    /// How large pictures are, as they come.
    size: Size,
    plan: Plan,
    cadence: Cadence,
    bytes: Vec<u8>,
    see: See,
}

impl Capture {
    fn open(source: IMFMediaSource, plan: Plan, work: &Arc<Work>, see: See) -> Result<Self> {
        let arrived = Arc::<Mutex<Arrived>>::default();
        let callback: IMFSourceReaderCallback = Callback {
            arrived: Arc::clone(&arrived),
            work: Arc::clone(work),
        }
        .into();
        let mut attributes = None;
        // SAFETY: the place lives until the calls return, and the reader counts what it keeps.
        let reader = unsafe {
            MFCreateAttributes(&raw mut attributes, 2)?;
            let attributes = attributes.ok_or_else(Error::empty)?;
            attributes.SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &callback)?;
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            MFCreateSourceReaderFromMediaSource(&source, &attributes)?
        };
        let mut capture = Self {
            source,
            reader,
            arrived,
            size: Size::default(),
            plan,
            cadence: Cadence::new(plan),
            bytes: Vec::new(),
            see,
        };
        capture.choose()?;
        capture.ask()?;
        Ok(capture)
    }

    /// Asks the camera for what fits the plan, and for pictures as they are encoded.
    fn choose(&mut self) -> Result<()> {
        let modes = self.modes();
        let known: Vec<Mode> = modes.iter().map(|(mode, _)| *mode).collect();
        let (mode, kind) = best_mode(&known, self.plan)
            .and_then(|index| modes.get(index))
            .ok_or_else(Error::empty)?;
        tracing::debug!(?mode, "a mode of the camera");

        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a rate is small and positive"
        )]
        let rate = mode.rate.round().max(1.0) as u32;
        // SAFETY: they take only types and values that live long enough.
        unsafe {
            self.reader.SetCurrentMediaType(PICTURES, None, kind)?;
            let wanted = media::media_type(&MFVideoFormat_NV12, mode.size, rate)?;
            wanted.SetUINT32(
                &MF_MT_YUV_MATRIX,
                MFVideoTransferMatrix_BT601.0.cast_unsigned(),
            )?;
            self.reader.SetCurrentMediaType(PICTURES, None, &wanted)?;
        }
        self.size = mode.size;
        Ok(())
    }

    fn modes(&self) -> Vec<(Mode, IMFMediaType)> {
        (0..)
            // SAFETY: it takes only numbers. An error means that there are no more.
            .map_while(|index| unsafe { self.reader.GetNativeMediaType(PICTURES, index) }.ok())
            .filter_map(|kind| Some((mode(&kind)?, kind)))
            .collect()
    }

    fn ask(&self) -> Result<()> {
        // SAFETY: a reader with a callback wants all places to be left out.
        unsafe { self.reader.ReadSample(PICTURES, 0, None, None, None, None) }
    }

    fn work(&mut self, work: &Work, opened: &mut dyn FnMut()) -> std::result::Result<(), Problem> {
        loop {
            match work.wait(Instant::now() + PATIENCE) {
                Wake::Stop => return Ok(()),
                Wake::Closed => return Err(Problem::Missing),
                Wake::Time => {
                    tracing::warn!("a camera gives no pictures");
                    return Err(Problem::Failed);
                }
                // The camera goes on as it is, and what it gives becomes smaller or fewer.
                Wake::Plan(plan) => {
                    self.plan = plan;
                    self.cadence.set(plan);
                }
                Wake::Picture => {
                    if self.take().map_err(|error| problem(&error))? {
                        opened();
                    }
                }
            }
        }
    }

    /// Whether there was a picture. A camera that wakes up sometimes says that there is none.
    fn take(&mut self) -> Result<bool> {
        let (sample, failure, is_over) = {
            let mut arrived = self.arrived.lock();
            (
                arrived.sample.take(),
                arrived.failure.take(),
                arrived.is_over,
            )
        };
        if let Some(error) = failure {
            return Err(error);
        }
        if is_over {
            return Err(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED.into());
        }

        self.ask()?;
        let Some(sample) = sample else {
            return Ok(false);
        };
        let now = Instant::now();
        if self.cadence.is_due(now) {
            self.cadence.changed(now);
            let picture = self.picture(&sample)?;
            (self.see)(picture, now);
        }
        Ok(true)
    }

    fn picture(&mut self, sample: &IMFSample) -> Result<Arc<dyn Picture>> {
        let (stride, lines) = (self.size.width as usize, self.size.height as usize);
        self.bytes.resize(stride * (lines + lines / 2), 0);
        // SAFETY: it does not write more than there is room for.
        let copied = unsafe {
            let buffer = sample.GetBufferByIndex(0)?;
            buffer
                .cast::<IMF2DBuffer>()
                .and_then(|buffer| buffer.ContiguousCopyTo(&mut self.bytes))
        };
        if copied.is_err() {
            media::with_bytes(sample, |bytes| {
                let length = bytes.len().min(self.bytes.len());
                self.bytes[..length].copy_from_slice(&bytes[..length]);
            })?;
        }

        let mut picture = MemoryPicture::new(self.size);
        separate(
            &self.bytes,
            stride,
            lines,
            &mut picture.planes_mut(),
            self.size,
        );
        let size = self.plan.size_of(self.size);
        Ok(Arc::new(picture).part(Part::all(self.size), size))
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // The light of the camera goes out with this. What fails here is gone anyway.
        // SAFETY: it takes nothing, and nothing uses the source afterwards.
        let _ = unsafe { self.source.Shutdown() };
    }
}

fn mode(kind: &IMFMediaType) -> Option<Mode> {
    let halves = |value: u64| {
        let low = |value: u64| u32::try_from(value & u64::from(u32::MAX)).unwrap_or_default();
        (low(value >> 32), low(value))
    };
    // SAFETY: they take only keys.
    let (size, rate, format) = unsafe {
        (
            halves(kind.GetUINT64(&MF_MT_FRAME_SIZE).ok()?),
            halves(kind.GetUINT64(&MF_MT_FRAME_RATE).ok()?),
            kind.GetGUID(&MF_MT_SUBTYPE).ok()?,
        )
    };
    let size = Size::new(size.0, size.1);
    (!size.is_empty() && size == size.even()).then(|| Mode {
        size,
        rate: f64::from(rate.0) / f64::from(rate.1.max(1)),
        is_compressed: format == MFVideoFormat_MJPG || format == MFVideoFormat_H264,
    })
}

#[implement(IMFSourceReaderCallback)]
struct Callback {
    arrived: Arc<Mutex<Arrived>>,
    work: Arc<Work>,
}

impl IMFSourceReaderCallback_Impl for Callback_Impl {
    fn OnReadSample(
        &self,
        status: HRESULT,
        _: u32,
        flags: u32,
        _: i64,
        sample: Ref<IMFSample>,
    ) -> Result<()> {
        let has = |flag: i32| flags & flag.cast_unsigned() != 0;
        {
            let mut arrived = self.arrived.lock();
            arrived.sample = sample.cloned();
            arrived.failure = status.ok().err();
            arrived.is_over =
                has(MF_SOURCE_READERF_ENDOFSTREAM.0) || has(MF_SOURCE_READERF_ERROR.0);
        }
        self.work.has_picture();
        Ok(())
    }

    fn OnFlush(&self, _: u32) -> Result<()> {
        Ok(())
    }

    fn OnEvent(&self, _: u32, _: Ref<IMFMediaEvent>) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::mpsc::channel};

    use windows::{
        Win32::Media::MediaFoundation::{
            MF_OBJECT_TYPE, MF_RESOLUTION_MEDIASOURCE, MFCreateSourceResolver,
        },
        core::HSTRING,
    };

    use super::*;
    use crate::worker::Worker;

    const SIZE: Size = Size::new(64, 48);
    const RATE: u32 = 10;

    /// A film of grey pictures without compression, each brighter than the last. For this
    /// computer it is the same as a camera.
    fn film(levels: &[u8]) -> Vec<u8> {
        let number = |value: u32| value.to_le_bytes().to_vec();
        let chunk = |name: &str, content: Vec<u8>| {
            let length = u32::try_from(content.len()).unwrap();
            [name.as_bytes().to_vec(), number(length), content].concat()
        };
        let list = |name: &str, content: Vec<u8>| {
            chunk("LIST", [name.as_bytes().to_vec(), content].concat())
        };
        let count = u32::try_from(levels.len()).unwrap();
        let length = SIZE.width * SIZE.height * 2;

        let header = [
            1_000_000 / RATE,
            length * RATE,
            0,
            0,
            count,
            0,
            1,
            length,
            SIZE.width,
            SIZE.height,
            0,
            0,
            0,
            0,
        ];
        let stream = [
            0,
            0,
            0,
            1,
            RATE,
            0,
            count,
            length,
            0,
            0,
            0,
            SIZE.height << 16 | SIZE.width,
        ];
        let format = [
            40,
            SIZE.width,
            SIZE.height,
            16 << 16 | 1,
            u32::from_le_bytes(*b"YUY2"),
            length,
            0,
            0,
            0,
            0,
        ];
        let numbers = |values: &[u32]| values.iter().flat_map(|value| number(*value)).collect();
        let stream: Vec<u8> = numbers(&stream);
        let headers = [
            chunk("avih", numbers(&header)),
            list(
                "strl",
                [
                    chunk("strh", [b"vidsYUY2".to_vec(), stream].concat()),
                    chunk("strf", numbers(&format)),
                ]
                .concat(),
            ),
        ];
        let pictures = levels.iter().flat_map(|&level| {
            let pixels = [level, 128].repeat(length as usize / 2);
            chunk("00db", pixels)
        });
        chunk(
            "RIFF",
            [
                b"AVI ".to_vec(),
                list("hdrl", headers.concat()),
                list("movi", pictures.collect()),
            ]
            .concat(),
        )
    }

    fn opened(path: &std::path::Path) -> IMFMediaSource {
        use_media().unwrap();
        let (mut kind, mut source) = (MF_OBJECT_TYPE::default(), None);
        // SAFETY: the places live until the calls return.
        unsafe {
            let resolver = MFCreateSourceResolver().unwrap();
            let flags = MF_RESOLUTION_MEDIASOURCE.0.cast_unsigned();
            let path = HSTRING::from(path);
            resolver
                .CreateObjectFromURL(&path, flags, None, &raw mut kind, &raw mut source)
                .unwrap();
        }
        source.unwrap().cast().unwrap()
    }

    #[test]
    fn pictures_come_as_encoders_take_them_until_the_camera_is_gone() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("film.avi");
        fs::write(&path, film(&[40, 80, 120, 160])).unwrap();
        let (tell, pictures) = channel();
        let (end, ended) = channel();
        let plan = Plan {
            most: Some(Size::new(32, 32)),
            // A file gives them as fast as it can.
            rate: 100_000,
        };

        let worker = Worker::open(
            "test",
            plan,
            move |problem| end.send(problem).unwrap(),
            move |work, open| {
                let see: See = Box::new(move |picture, _| tell.send(picture).unwrap());
                let source = opened(&path);
                Capture::open(source, plan, work, see)
                    .unwrap()
                    .work(work, open)
            },
        )
        .unwrap();
        assert_eq!(ended.recv_timeout(PATIENCE), Ok(Problem::Missing));
        drop(worker);

        let light: Vec<u8> = pictures
            .iter()
            .map(|picture: Arc<dyn Picture>| {
                assert_eq!(picture.size(), Size::new(32, 24));
                let planes = picture.planes().unwrap();
                assert!(planes.u.iter().all(|value| value.abs_diff(128) < 2));
                planes.y[planes.y.len() / 2]
            })
            .collect();
        assert_eq!(light, [40, 80, 120, 160]);
    }
}
