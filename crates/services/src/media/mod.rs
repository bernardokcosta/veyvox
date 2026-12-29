//! What uploaded files are and what can be shown of them.

mod jpeg;
mod programs;

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use image::ImageFormat;
use tokio::sync::Semaphore;

use self::programs::Programs;
use crate::{Failure, Result};

/// Pictures unpacked at the same time. Each can take `veyvox-images`'s most memory.
const PICTURES_AT_ONCE: usize = 2;
/// Videos looked at at the same time.
const VIDEOS_AT_ONCE: usize = 2;
/// Taking metadata out holds the photo in memory twice. Real ones are far smaller.
const MAX_PHOTO: u64 = 64 * 1024 * 1024;
const OTHER: &str = "application/octet-stream";

/// The type of a file with this ending, `application/octet-stream` for all that no
/// browser shows.
#[must_use]
pub fn content_type(name: &str) -> &'static str {
    let ending = Path::new(name)
        .extension()
        .and_then(|ending| ending.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    match ending.as_str() {
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "tiff" => "image/tiff",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "aac" => "audio/aac",
        "opus" => "audio/opus",
        "pdf" => "application/pdf",
        _ => OTHER,
    }
}

/// Whether browsers play a video with this codec. `None` if some may: the client
/// tries then and offers the download if it does not work.
fn is_playable(content_type: &str, codec: &str) -> Option<bool> {
    const NOWHERE: [&str; 14] = [
        "hevc",
        "hvc1",
        "hev1",
        "h265",
        "prores",
        "wmv1",
        "wmv2",
        "wmv3",
        "vc1",
        "mpeg1video",
        "mpeg2video",
        "dnxhd",
        "mjpeg",
        "vp6",
    ];
    const EVERYWHERE: [&str; 7] = ["h264", "avc1", "vp8", "vp9", "av1", "av01", "theora"];
    const CONTAINERS: [&str; 3] = ["video/mp4", "video/webm", "video/ogg"];
    let codec = codec.trim().to_ascii_lowercase();

    if NOWHERE.contains(&codec.as_str()) || codec == "vp6f" {
        Some(false)
    } else if EVERYWHERE.contains(&codec.as_str()) && CONTAINERS.contains(&content_type) {
        Some(true)
    } else {
        None
    }
}

/// What can be shown of a file before it is opened.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Preview {
    /// How large it appears.
    pub(crate) size: Option<(u32, u32)>,
    /// Seconds.
    pub(crate) duration: Option<f64>,
    /// Whether browsers play it.
    pub(crate) is_playable: Option<bool>,
    /// Whether a small picture was written.
    pub(crate) has_small: bool,
}

/// Looks at files, a few at a time. Cheap to clone; all clones are the same.
#[derive(Clone)]
pub(crate) struct Media(Arc<Parts>);

struct Parts {
    pictures: Semaphore,
    videos: Semaphore,
    programs: Programs,
}

impl Media {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Parts {
            pictures: Semaphore::new(PICTURES_AT_ONCE),
            videos: Semaphore::new(VIDEOS_AT_ONCE),
            programs: Programs::default(),
        }))
    }

    /// Does work on pictures on a thread for it, once there is memory for it.
    ///
    /// # Errors
    ///
    /// Fails if the work panics.
    pub(crate) async fn work<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T> {
        let _turn = self.0.pictures.acquire().await;

        tokio::task::spawn_blocking(work)
            .await
            .map_err(|error| Failure::Broken(format!("work on a picture: {error}")))
    }

    /// Takes metadata out of a photo and finds out what can be shown of the file at
    /// `path`. Its small picture, if it needs one, is written to `small`. Nothing
    /// that fails here keeps somebody from sending a file.
    ///
    /// # Errors
    ///
    /// Fails only if the server breaks.
    pub(crate) async fn prepare(
        &self,
        path: &Path,
        content_type: &'static str,
        small: &Path,
    ) -> Result<Preview> {
        if content_type.starts_with("image/") {
            return self.prepare_picture(path, content_type, small).await;
        }
        if !content_type.starts_with("video/") && !content_type.starts_with("audio/") {
            return Ok(Preview::default());
        }

        let _turn = self.0.videos.acquire().await;
        if !self.0.programs.are_there().await {
            return Ok(Preview::default());
        }
        let mut preview = Preview {
            duration: self.0.programs.duration(path).await,
            ..Preview::default()
        };
        if content_type.starts_with("video/") {
            let stream = self.0.programs.video_stream(path).await;
            preview.size = stream.size;
            preview.is_playable = stream
                .codec
                .and_then(|codec| is_playable(content_type, &codec));
            self.add_poster(path, small, &mut preview).await?;
        }
        Ok(preview)
    }

    async fn prepare_picture(
        &self,
        path: &Path,
        content_type: &'static str,
        small: &Path,
    ) -> Result<Preview> {
        let (from, to) = (path.to_owned(), small.to_owned());
        let known = self
            .work(move || {
                clean(&from);
                show(&from, &to)
            })
            .await?;
        if let Some(preview) = known {
            return Ok(preview);
        }

        // Formats that only the program can read.
        let mut preview = Preview::default();
        let _turn = self.0.videos.acquire().await;
        if content_type == "image/avif" && self.0.programs.are_there().await {
            self.add_poster(path, small, &mut preview).await?;
        }
        Ok(preview)
    }

    /// Adds the small picture of a frame. The frame is upright, so its size counts
    /// more than what the file says.
    async fn add_poster(&self, path: &Path, small: &Path, preview: &mut Preview) -> Result<()> {
        let Some(frame) = self.0.programs.frame(path).await else {
            return Ok(());
        };

        let to = small.to_owned();
        let written = self
            .work(move || veyvox_images::write_poster(&frame, &to))
            .await?;
        match written {
            Ok(size) => {
                preview.size = Some(size);
                preview.has_small = true;
            }
            Err(error) => tracing::warn!(%error, "a video has no small picture"),
        }
        Ok(())
    }
}

/// How large a picture is and, written to `to`, a smaller one. `None` if it is not
/// one we can read.
fn show(from: &Path, to: &Path) -> Option<Preview> {
    let look = veyvox_images::look(io::BufReader::new(fs::File::open(from).ok()?)).ok()?;
    let small = veyvox_images::write_thumbnail(from, to);

    Some(Preview {
        size: Some((look.width, look.height)),
        has_small: small.unwrap_or_else(|error| {
            tracing::warn!(%error, "a picture has no small one");
            false
        }),
        ..Preview::default()
    })
}

/// Takes the metadata out of a photo in its place. One that cannot be cleaned stays
/// as it is.
fn clean(path: &Path) {
    if let Err(error) = try_to_clean(path) {
        tracing::warn!(%error, "a photo keeps its metadata");
    }
}

fn try_to_clean(path: &Path) -> io::Result<()> {
    if fs::metadata(path)?.len() > MAX_PHOTO {
        return Ok(());
    }
    let Ok(look) = veyvox_images::look(io::BufReader::new(fs::File::open(path)?)) else {
        return Ok(());
    };
    if look.format != ImageFormat::Jpeg {
        return Ok(());
    }

    let photo = fs::read(path)?;
    let Some(clean) = jpeg::without_metadata(&photo, look.orientation.to_exif()) else {
        return Ok(());
    };
    let new: PathBuf = path.with_extension("clean");
    fs::write(&new, clean)
        .and_then(|()| fs::rename(&new, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&new);
        })
}

#[cfg(test)]
mod tests {
    use image::{DynamicImage, ImageReader};
    use rstest::rstest;
    use tempfile::TempDir;

    use super::*;

    #[rstest]
    #[case("a.PNG", "image/png")]
    #[case("a.tar.gz", OTHER)]
    #[case("a.html", OTHER)]
    #[case("png", OTHER)]
    fn a_type_follows_from_the_ending(#[case] name: &str, #[case] expected: &str) {
        assert_eq!(content_type(name), expected);
    }

    #[rstest]
    #[case::hevc_never("video/mp4", "HEVC", Some(false))]
    #[case::h264_in_mp4("video/mp4", "h264", Some(true))]
    #[case::h264_in_quicktime("video/quicktime", "h264", None)]
    #[case::unknown("video/mp4", "new", None)]
    fn a_codec_plays_or_does_not(
        #[case] content_type: &str,
        #[case] codec: &str,
        #[case] expected: Option<bool>,
    ) {
        assert_eq!(is_playable(content_type, codec), expected);
    }

    async fn prepare(picture: &DynamicImage, name: &str) -> (Preview, TempDir) {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join(name);
        picture.save(&path).unwrap();

        let small = directory.path().join("small");
        let preview = Media::new()
            .prepare(&path, content_type(name), &small)
            .await
            .unwrap();
        (preview, directory)
    }

    #[tokio::test]
    async fn a_wide_photo_gets_a_small_one() {
        let (preview, directory) = prepare(&DynamicImage::new_rgb8(1600, 400), "a.jpg").await;

        assert_eq!(preview.size, Some((1600, 400)));
        assert!(preview.has_small);
        let small = ImageReader::open(directory.path().join("small"))
            .unwrap()
            .with_guessed_format()
            .unwrap();
        assert_eq!(small.into_dimensions().unwrap(), (800, 200));
    }

    #[tokio::test]
    async fn a_picture_that_is_small_enough_gets_none() {
        let (preview, directory) = prepare(&DynamicImage::new_rgb8(800, 900), "a.png").await;

        assert_eq!((preview.size, preview.has_small), (Some((800, 900)), false));
        assert!(!directory.path().join("small").exists());
    }

    #[tokio::test]
    async fn a_file_that_only_says_it_is_a_picture_has_no_size() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("a.png");
        fs::write(&path, "<script>").unwrap();

        let preview = Media::new()
            .prepare(&path, "image/png", &directory.path().join("small"))
            .await
            .unwrap();

        assert_eq!(preview, Preview::default());
    }
}
