//! `ffmpeg` and `ffprobe`, if the machine has them. Without them videos are sent and
//! played all the same; they only have no picture and no length before.

use std::{ffi::OsStr, path::Path, process::Stdio, time::Duration};

use serde::Deserialize;
use tokio::{
    io::AsyncReadExt as _,
    process::Command,
    sync::Mutex,
    time::{Instant, timeout},
};

/// How long one look at a file may take.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long the programs may take to say that they are there.
const GREETING: Duration = Duration::from_secs(5);
/// When to look for them again.
const RETRY: Duration = Duration::from_secs(30);
/// The largest frame, as PNG.
const MAX_FRAME: u64 = 50 * 1024 * 1024;
/// The most text about a file.
const MAX_TEXT: u64 = 64 * 1024;
/// A file is only read as what it can be here. Playlists name other files and
/// addresses, which would be opened too: they are no videos, whatever their ending.
const ONLY_MEDIA: [&str; 4] = [
    "-protocol_whitelist",
    "file,pipe",
    "-format_whitelist",
    "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mp3,ogg,wav,flac,aac",
];

/// Whether the programs were there when we last looked.
#[derive(Default)]
pub(super) struct Programs(Mutex<Option<Seen>>);

enum Seen {
    There,
    MissingAt(Instant),
}

/// What a video consists of.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct VideoStream {
    pub(super) size: Option<(u32, u32)>,
    pub(super) codec: Option<String>,
}

impl Programs {
    /// Whether they can be used. Many who ask at once wait for one look.
    pub(super) async fn are_there(&self) -> bool {
        let mut seen = self.0.lock().await;
        match *seen {
            Some(Seen::There) => return true,
            Some(Seen::MissingAt(at)) if at.elapsed() < RETRY => return false,
            _ => {}
        }

        let answer = output("ffprobe", [OsStr::new("-version")], MAX_TEXT, GREETING).await;
        let are_there = answer.is_some();
        if !are_there {
            tracing::warn!("without ffmpeg, videos have no small picture and no length");
        }
        *seen = Some(if are_there {
            Seen::There
        } else {
            Seen::MissingAt(Instant::now())
        });
        are_there
    }

    /// Seconds, rounded to two places.
    pub(super) async fn duration(&self, path: &Path) -> Option<f64> {
        let text = probe(path, &["-show_entries", "format=duration"]).await?;
        read_duration(&text)
    }

    /// The first video of a file.
    pub(super) async fn video_stream(&self, path: &Path) -> VideoStream {
        let wanted = [
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,codec_name",
        ];
        probe(path, &wanted)
            .await
            .map_or_default(|text| read_stream(&text))
    }

    /// A frame of a video, as PNG: the one after a second, or the first of one that
    /// is shorter.
    pub(super) async fn frame(&self, path: &Path) -> Option<Vec<u8>> {
        for second in ["1", "0"] {
            let arguments = ["-nostdin", "-v", "error"]
                .into_iter()
                .chain(ONLY_MEDIA)
                .chain(["-ss", second, "-i"])
                .map(OsStr::new)
                .chain([path.as_os_str()])
                .chain(
                    ["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"].map(OsStr::new),
                );

            let frame = output("ffmpeg", arguments, MAX_FRAME, PATIENCE).await;
            if let Some(frame) = frame.filter(|frame| !frame.is_empty()) {
                return Some(frame);
            }
        }
        None
    }
}

async fn probe(path: &Path, wanted: &[&str]) -> Option<Vec<u8>> {
    let arguments = ["-v", "error"]
        .iter()
        .chain(&ONLY_MEDIA)
        .chain(wanted)
        .chain(&["-of", "json", "-i"])
        .map(OsStr::new)
        .chain([path.as_os_str()]);
    output("ffprobe", arguments, MAX_TEXT, PATIENCE).await
}

/// What a program writes, `None` if it fails, writes more than `most` bytes or takes
/// longer than `patience`. It is ended then.
async fn output<'a>(
    program: &str,
    arguments: impl IntoIterator<Item = &'a OsStr>,
    most: u64,
    patience: Duration,
) -> Option<Vec<u8>> {
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;

    timeout(patience, async {
        let mut bytes = Vec::new();
        let length = stdout.take(most + 1).read_to_end(&mut bytes).await.ok()?;
        if u64::try_from(length).ok()? > most {
            return None;
        }
        child.wait().await.ok()?.success().then_some(bytes)
    })
    .await
    .ok()?
}

fn read_duration(text: &[u8]) -> Option<f64> {
    #[derive(Deserialize)]
    struct Answer {
        format: Format,
    }
    #[derive(Deserialize)]
    struct Format {
        duration: String,
    }

    let answer: Answer = serde_json::from_slice(text).ok()?;
    let seconds: f64 = answer.format.duration.parse().ok()?;
    seconds
        .is_finite()
        .then(|| (seconds * 100.0).round() / 100.0)
}

fn read_stream(text: &[u8]) -> VideoStream {
    #[derive(Default, Deserialize)]
    struct Answer {
        streams: Vec<Stream>,
    }
    #[derive(Deserialize)]
    struct Stream {
        width: Option<u32>,
        height: Option<u32>,
        codec_name: Option<String>,
    }

    let answer: Answer = serde_json::from_slice(text).unwrap_or_default();
    let Some(stream) = answer.streams.into_iter().next() else {
        return VideoStream::default();
    };
    VideoStream {
        size: stream
            .width
            .zip(stream.height)
            .filter(|(width, height)| *width > 0 && *height > 0),
        codec: stream.codec_name.filter(|codec| !codec.is_empty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_is_read_and_rounded() {
        assert_eq!(
            read_duration(br#"{"format":{"duration":"12.345678"}}"#),
            Some(12.35)
        );
        assert_eq!(read_duration(br#"{"format":{"duration":"N/A"}}"#), None);
        assert_eq!(read_duration(br#"{"format":{}}"#), None);
    }

    #[test]
    fn a_stream_says_its_size_and_codec_if_it_has_them() {
        assert_eq!(
            read_stream(br#"{"streams":[{"codec_name":"hevc","width":1920,"height":1080}]}"#),
            VideoStream {
                size: Some((1920, 1080)),
                codec: Some("hevc".to_owned())
            }
        );
        assert_eq!(read_stream(br#"{"streams":[]}"#), VideoStream::default());
        assert_eq!(read_stream(b"no answer"), VideoStream::default());
    }

    #[tokio::test]
    async fn a_program_that_is_not_there_writes_nothing() {
        let nothing = output("veyvox-no-such-program", [], 10, GREETING).await;

        assert_eq!(nothing, None);
    }
}
