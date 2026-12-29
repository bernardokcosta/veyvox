//! What this computer has.

use std::{
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ExtendedColorType, ImageEncoder as _, codecs::jpeg::JpegEncoder, codecs::png};
use veyvox_audio::devices as audio;
use veyvox_call::engine::{Device, Devices, EngineNews, Problem, Shareable};
use veyvox_video::{Image, Picker, Source, SourceKind};

use crate::news::News;

/// How exact the picture of a window is, up to 100. It is as large as a hand.
const QUALITY: u8 = 80;

/// The same problem in the words of a call.
pub(crate) const fn sound_problem(problem: veyvox_audio::Problem) -> Problem {
    match problem {
        veyvox_audio::Problem::Denied => Problem::Denied,
        veyvox_audio::Problem::Missing => Problem::Missing,
        veyvox_audio::Problem::Busy => Problem::Busy,
        veyvox_audio::Problem::Unsupported | veyvox_audio::Problem::Failed => Problem::Failed,
    }
}

/// The same problem in the words of a call.
pub(crate) const fn picture_problem(problem: veyvox_video::Problem) -> Problem {
    match problem {
        veyvox_video::Problem::Denied => Problem::Denied,
        veyvox_video::Problem::Cancelled => Problem::Cancelled,
        veyvox_video::Problem::Missing => Problem::Missing,
        veyvox_video::Problem::Busy => Problem::Busy,
        veyvox_video::Problem::Failed => Problem::Failed,
    }
}

/// Everything that can be chosen. Asks the system, which takes a moment.
pub(crate) fn all(sounds: audio::Devices) -> Devices {
    let device = |device: audio::Device| Device {
        id: device.id,
        name: device.name,
    };
    let mut microphones = sounds.microphones.iter();
    let cameras = veyvox_video::cameras().unwrap_or_else(|problem| {
        tracing::warn!(%problem, "the cameras are not known");
        Vec::new()
    });
    Devices {
        default_microphone: microphones
            .find(|device| device.is_default)
            .map(|device| device.id.clone()),
        microphones: sounds.microphones.into_iter().map(device).collect(),
        speakers: sounds.speakers.into_iter().map(device).collect(),
        cameras: cameras
            .into_iter()
            .map(|camera| Device {
                id: camera.id,
                name: camera.name,
            })
            .collect(),
        shares_screen: Some(true),
        system_asks: veyvox_video::picks_source() == Picker::System,
        makes_sdr: Some(veyvox_video::MAKES_SDR),
        ..Devices::default()
    }
}

/// Answers a question that takes a moment, on a thread of its own. Whoever asks again
/// meanwhile gets the same answer.
#[derive(Default)]
pub(crate) struct Asked(Arc<AtomicBool>);

impl Asked {
    pub(crate) fn answer(&self, news: &News, answer: impl FnOnce() -> EngineNews + Send + 'static) {
        if self.0.swap(true, Ordering::AcqRel) {
            return;
        }
        let (is_asked, news) = (Arc::clone(&self.0), news.clone());
        let begun = thread::Builder::new()
            .name("question".to_owned())
            .spawn(move || {
                let answer = answer();
                is_asked.store(false, Ordering::Release);
                news.tell(answer);
            });
        if let Err(error) = begun {
            tracing::error!(%error, "no thread for a question");
            self.0.store(false, Ordering::Release);
        }
    }
}

/// Everything that can be shared.
pub(crate) fn shareables() -> Vec<Shareable> {
    let sources = veyvox_video::sources().unwrap_or_else(|problem| {
        tracing::warn!(%problem, "what can be shared is not known");
        Vec::new()
    });
    sources.into_iter().map(shareable).collect()
}

fn shareable(source: Source) -> Shareable {
    Shareable {
        id: source.id,
        name: source.name,
        is_screen: source.kind == SourceKind::Screen,
        thumbnail: source.thumbnail.filter(is_whole).as_ref().and_then(jpeg),
        icon: source.icon.filter(is_whole).as_ref().and_then(png),
    }
}

/// Whether there are as many pixels as it says.
fn is_whole(image: &Image) -> bool {
    let pixels = image.size.width as usize * image.size.height as usize;
    image.rgba.len() == 4 * pixels
}

/// Without what shines through, which nothing on a screen does.
fn jpeg(image: &Image) -> Option<String> {
    let pixels = image.rgba.as_chunks::<4>().0;
    let rgb: Vec<u8> = pixels.iter().flat_map(|it| [it[0], it[1], it[2]]).collect();
    let mut file = Vec::new();
    let size = image.size;
    JpegEncoder::new_with_quality(&mut file, QUALITY)
        .write_image(&rgb, size.width, size.height, ExtendedColorType::Rgb8)
        .inspect_err(|error| tracing::debug!(%error, "a picture was not written"))
        .ok()?;
    Some(format!("data:image/jpeg;base64,{}", STANDARD.encode(file)))
}

fn png(image: &Image) -> Option<String> {
    let mut file = Cursor::new(Vec::new());
    let size = image.size;
    png::PngEncoder::new(&mut file)
        .write_image(
            &image.rgba,
            size.width,
            size.height,
            ExtendedColorType::Rgba8,
        )
        .inspect_err(|error| tracing::debug!(%error, "a picture was not written"))
        .ok()?;
    let file = STANDARD.encode(file.into_inner());
    Some(format!("data:image/png;base64,{file}"))
}

#[cfg(test)]
mod tests {
    use veyvox_video::Size;

    use super::*;

    #[test]
    fn what_can_be_shared_has_pictures_that_can_be_shown() {
        let picture = Image {
            size: Size::new(4, 2),
            rgba: vec![200; 4 * 2 * 4],
        };
        let shown = shareable(Source {
            id: "1".to_owned(),
            name: "Notes".to_owned(),
            kind: SourceKind::Window,
            thumbnail: Some(picture.clone()),
            icon: Some(picture),
        });

        assert!(!shown.is_screen);
        for (address, format) in [
            (shown.thumbnail.unwrap(), image::ImageFormat::Jpeg),
            (shown.icon.unwrap(), image::ImageFormat::Png),
        ] {
            let file = STANDARD.decode(address.split_once(',').unwrap().1).unwrap();
            let read = image::load_from_memory_with_format(&file, format).unwrap();
            assert_eq!((read.width(), read.height()), (4, 2));
        }
    }

    #[test]
    fn a_broken_picture_is_left_out() {
        let broken = Image {
            size: Size::new(4, 2),
            rgba: Vec::new(),
        };
        let shown = shareable(Source {
            id: "1".to_owned(),
            name: String::new(),
            kind: SourceKind::Screen,
            thumbnail: Some(broken.clone()),
            icon: Some(broken),
        });
        assert_eq!((shown.thumbnail, shown.icon), (None, None));
    }
}
