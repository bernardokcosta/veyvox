//! Files on their way into a message: chosen, pasted, and made ready.

use std::{
    fmt, fs,
    io::{self, Cursor, Read as _},
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::ImageFormat;
use tempfile::NamedTempFile;
use tokio::sync::{Semaphore, watch};
use veyvox_client::files::{Content, Outbound};
use veyvox_film::{HEAVY, LARGEST};
use veyvox_images::Fit;
use veyvox_ui::{Area, Prepared, Shown};

/// The folder for pictures that exist nowhere else until they are sent.
const FOLDER: &str = "outgoing";
/// The server forgets an upload that is not finished after a day. Nobody needs its file then.
const KEPT_FOR: Duration = Duration::from_hours(48);
/// What is larger is no photo, and is not unpacked to look at it.
const LARGEST_PICTURE: u64 = 64 * 1024 * 1024;
/// Pictures that are unpacked at the same time. Each can take a lot of memory.
const AT_ONCE: usize = 2;
/// What a picture that was pasted is called, as in a browser.
const PASTED: &str = "image.png";

/// A picture as small as the message field shows it, for sharp screens.
const PREVIEW: Fit = Fit {
    formats: &[
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::WebP,
        ImageFormat::Gif,
    ],
    side: 300,
    quality: 80,
    may_move: false,
    max_pixels: 100_000_000,
};

/// A picture as large as it is shown to cut something out of it.
const LARGE: Fit = Fit {
    side: 1400,
    ..PREVIEW
};

/// Makes a film lighter: the one in the first file goes to the second one. It says how much of a
/// hundred is done, and at the end whether the new one is better sent.
pub type Lighter = Arc<
    dyn Fn(PathBuf, PathBuf, watch::Sender<u8>) -> Pin<Box<dyn Future<Output = bool> + Send>>
        + Send
        + Sync,
>;

/// The files that are about to be sent: made smaller, cut, or pasted and kept until then.
#[derive(Clone)]
pub struct Attachments {
    folder: Arc<Path>,
    turns: Arc<Semaphore>,
    lighter: Lighter,
    /// One film after the other: each has the whole graphics card.
    films: Arc<Semaphore>,
}

impl fmt::Debug for Attachments {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut about = to.debug_struct("Attachments");
        about.field("folder", &self.folder).finish_non_exhaustive()
    }
}

impl Attachments {
    /// Below this folder. What was left there long ago is removed.
    ///
    /// # Errors
    ///
    /// The disk refuses.
    pub fn open(folder: &Path, lighter: Lighter) -> io::Result<Self> {
        let folder = folder.join(FOLDER);
        fs::create_dir_all(&folder)?;
        for file in fs::read_dir(&folder)?.flatten() {
            let changed = file.metadata().and_then(|about| about.modified());
            let age = changed.map(|at| SystemTime::now().duration_since(at).unwrap_or_default());
            if age.is_ok_and(|age| age > KEPT_FOR) {
                remove(&file.path());
            }
        }
        Ok(Self {
            folder: folder.into(),
            turns: Arc::new(Semaphore::new(AT_ONCE)),
            lighter,
            films: Arc::new(Semaphore::new(1)),
        })
    }

    /// Where they are. What is put there is removed once it is sent, or when it is old.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Looks at a file. A photo or a film gets lighter if it `may_shrink`. That takes a while
    /// for a film: `tell` hears how much of a hundred is done. `None` if it cannot be read.
    pub async fn prepare(
        &self,
        file: Outbound,
        may_shrink: bool,
        tell: impl Fn(u8),
    ) -> Option<Prepared> {
        let attachments = self.clone();
        let look = move || {
            let prepared = attachments.prepared(file, may_shrink)?;
            let is_film = may_shrink && may_be_heavy_film(&prepared.file);
            Ok((prepared, is_film))
        };
        let (mut prepared, is_film) = self.work(look).await?;
        if is_film && let Some(film) = self.lighter_film(&prepared.file, tell).await {
            prepared.file = film;
        }
        Some(prepared)
    }

    /// A film that is better sent instead of this one, if there can be one.
    async fn lighter_film(&self, file: &Outbound, tell: impl Fn(u8)) -> Option<Outbound> {
        let Content::File(place) = &file.content else {
            return None;
        };
        let from = place.path().to_owned();
        tell(0);
        // Nobody closes it.
        let _turn = self.films.acquire().await.ok()?;
        let attachments = self.clone();
        let to = done(move || Ok(attachments.spare()?.into_temp_path())).await?;

        let (say, mut said) = watch::channel(0);
        let mut work = (self.lighter)(from.clone(), to.to_path_buf(), say);
        let is_lighter = loop {
            tokio::select! {
                biased;
                Ok(()) = said.changed() => tell(*said.borrow_and_update()),
                is_lighter = &mut work => break is_lighter,
            }
        };
        if !is_lighter {
            return None;
        }
        let (attachments, name) = (self.clone(), renamed(&file.name, "mp4"));
        done(move || {
            let to = to.keep()?;
            let size = fs::metadata(&to)?.len();
            attachments.forget(&from);
            Ok(Outbound {
                name,
                size,
                content: Content::File(to.into()),
            })
        })
        .await
    }

    /// A picture that somebody chose, to be shown large. `None` if it is none.
    pub async fn open_picture(&self, file: Outbound) -> Option<Shown> {
        let work = move || {
            let source = content(&file)?;
            let look = veyvox_images::look(Cursor::new(&source)).map_err(io::Error::other)?;
            let shown = veyvox_images::fitted(&source, LARGE).map_err(io::Error::other)?;
            Ok(Shown {
                address: address(&shown),
                width: look.width,
                height: look.height,
            })
        };
        self.work(work).await
    }

    /// A part of a picture, as WebP.
    pub async fn cut(&self, file: Outbound, area: Area, most: Option<u32>) -> Option<Vec<u8>> {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        let area = veyvox_images::Area {
            x,
            y,
            width,
            height,
        };
        let work = move || {
            let source = content(&file)?;
            veyvox_images::cut(&source, area, most).map_err(io::Error::other)
        };
        self.work(work).await
    }

    /// Does something that takes long and a lot of memory, when it is its turn.
    async fn work<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> io::Result<T> + Send + 'static,
    ) -> Option<T> {
        // Nobody closes it.
        let _turn = self.turns.acquire().await.ok()?;
        done(work).await
    }

    fn prepared(&self, mut file: Outbound, may_shrink: bool) -> io::Result<Prepared> {
        let Content::File(place) = &file.content else {
            return Ok(Prepared {
                file,
                preview: None,
            });
        };
        let path = place.path().to_owned();
        let about = fs::metadata(&path)?;
        if !about.is_file() {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        file.size = about.len();
        // Better to know now than when the message is on its way.
        let is_picture = {
            let source = io::BufReader::new(fs::File::open(&path)?);
            file.size <= LARGEST_PICTURE && veyvox_images::look(source).is_ok()
        };
        if !is_picture {
            return Ok(Prepared {
                file,
                preview: None,
            });
        }

        let source = fs::read(&path)?;
        let photo = may_shrink
            .then(|| veyvox_images::lighter(&source))
            .flatten();
        let shown = photo.as_ref().map_or(&source, |photo| &photo.file);
        let preview = veyvox_images::fitted(shown, PREVIEW).ok();
        let preview = preview.as_deref().map(address);
        if let Some(photo) = photo {
            self.forget(&path);
            file = Outbound {
                name: renamed(&file.name, photo.extension),
                size: photo.file.len() as u64,
                content: Content::File(self.keep(&photo.file)?.into()),
            };
        }
        Ok(Prepared { file, preview })
    }

    /// Keeps a picture that was pasted until it is sent.
    ///
    /// # Errors
    ///
    /// The disk refuses.
    pub async fn pasted(&self, picture: Vec<u8>) -> io::Result<Outbound> {
        let size = picture.len() as u64;
        let attachments = self.clone();
        let kept = tokio::task::spawn_blocking(move || attachments.keep(&picture)).await;
        Ok(Outbound {
            name: PASTED.to_owned(),
            size,
            content: Content::File(kept.map_err(io::Error::other)??.into()),
        })
    }

    fn keep(&self, file: &[u8]) -> io::Result<PathBuf> {
        let kept = self.spare()?;
        fs::write(kept.path(), file)?;
        Ok(kept.into_temp_path().keep()?)
    }

    /// A new file in the folder, which goes again unless it is kept.
    fn spare(&self) -> io::Result<NamedTempFile> {
        let mut file = tempfile::Builder::new();
        file.prefix("").tempfile_in(&self.folder)
    }

    /// Removes a file if it is one of those that were only kept to be sent.
    pub fn forget(&self, path: &Path) {
        if path.parent() == Some(&self.folder) {
            remove(path);
        }
    }
}

fn may_be_heavy_film(file: &Outbound) -> bool {
    let Content::File(place) = &file.content else {
        return false;
    };
    let mut head = [0; 8];
    (HEAVY..=LARGEST).contains(&file.size)
        && fs::File::open(place.path())
            .and_then(|mut file| file.read_exact(&mut head))
            .is_ok_and(|()| veyvox_film::may_be_one(&head))
}

/// Everything in a file. `None` if it cannot be read.
pub async fn read(file: Outbound) -> Option<Vec<u8>> {
    done(move || content(&file)).await
}

/// Does something that waits for the disk, where that keeps nobody else waiting.
pub async fn done<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Option<T> {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(done)) => Some(done),
        Ok(Err(error)) => {
            tracing::warn!(%error, "a file cannot be read");
            None
        }
        Err(error) => {
            tracing::error!(%error, "nothing was done with a file");
            None
        }
    }
}

/// Everything that is in a file.
///
/// # Errors
///
/// If it cannot be read.
pub fn content(file: &Outbound) -> io::Result<Vec<u8>> {
    match &file.content {
        Content::File(place) => fs::read(place.path()),
        Content::Bytes(bytes) => Ok(bytes.to_vec()),
    }
}

/// Where a picture is that is nowhere else.
fn address(webp: &[u8]) -> String {
    format!("data:image/webp;base64,{}", BASE64_STANDARD.encode(webp))
}

/// Removes a file. It is no trouble if it is gone already.
pub fn remove(path: &Path) {
    if let Err(error) = fs::remove_file(path) {
        tracing::warn!(%error, "a file that nobody needs is still there");
    }
}

/// `photo.PNG` is `photo.webp` afterwards.
fn renamed(name: &str, extension: &str) -> String {
    let base = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    };
    format!("{base}.{extension}")
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, io::Write as _};

    use image::{DynamicImage, RgbImage};
    use tempfile::TempDir;

    use super::*;

    fn outbound(path: PathBuf) -> Outbound {
        Outbound {
            name: path.file_name().unwrap().to_str().unwrap().to_owned(),
            size: 0,
            content: Content::File(path.into()),
        }
    }

    fn open(folder: &Path) -> Attachments {
        Attachments::open(folder, Arc::new(|_, _, _| panic!("this is no film"))).unwrap()
    }

    /// Something that begins like a film and is as large as one.
    fn film(folder: &Path) -> Outbound {
        let path = folder.join("A film.mov");
        let file = fs::File::create(&path).unwrap();
        (&file).write_all(b"\0\0\0\x14ftypqt  ").unwrap();
        file.set_len(HEAVY).unwrap();
        outbound(path)
    }

    /// Makes films with one byte, if at all.
    fn cutter(is_worth_it: bool) -> Lighter {
        Arc::new(move |_, to, tell| {
            Box::pin(async move {
                for percent in [50, 100] {
                    tell.send(percent).unwrap();
                    tokio::task::yield_now().await;
                }
                fs::write(to, "x").unwrap();
                is_worth_it
            })
        })
    }

    /// A photo that is worth making lighter.
    fn photo(folder: &Path) -> Outbound {
        let mut state = 7_u32;
        let picture = RgbImage::from_fn(700, 500, |_, _| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb([state.to_be_bytes()[0] & 63; 3])
        });
        let path = folder.join("A photo.PNG");
        let picture = DynamicImage::from(picture);
        picture.save_with_format(&path, ImageFormat::Png).unwrap();
        outbound(path)
    }

    fn path(file: &Outbound) -> &Path {
        match &file.content {
            Content::File(place) => place.path(),
            Content::Bytes(_) => panic!("it is not on the disk"),
        }
    }

    fn kept(folder: &TempDir) -> usize {
        fs::read_dir(folder.path().join(FOLDER)).unwrap().count()
    }

    #[tokio::test]
    async fn a_photo_is_sent_lighter_and_stays_where_it_was() {
        let folder = TempDir::new().unwrap();
        let attachments = open(folder.path());
        let original = photo(folder.path());

        let prepared = attachments
            .prepare(original.clone(), true, |_| {})
            .await
            .unwrap();

        assert_eq!(prepared.file.name, "A photo.webp");
        assert_eq!(
            fs::metadata(path(&prepared.file)).unwrap().len(),
            prepared.file.size
        );
        assert!(prepared.preview.unwrap().starts_with("data:image/webp"));
        assert!(path(&original).exists());

        attachments.forget(path(&prepared.file));
        attachments.forget(path(&original));
        assert_eq!(kept(&folder), 0);
        assert!(path(&original).exists());
    }

    #[tokio::test]
    async fn whoever_wants_the_original_sends_it() {
        let folder = TempDir::new().unwrap();
        let attachments = open(folder.path());
        let original = photo(folder.path());

        let prepared = attachments
            .prepare(original.clone(), false, |_| {})
            .await
            .unwrap();

        assert_eq!(prepared.file.content, original.content);
        assert!(prepared.file.size > 0);
        assert!(prepared.preview.is_some());
    }

    #[tokio::test]
    async fn a_picture_that_was_pasted_is_kept_once() {
        let folder = TempDir::new().unwrap();
        let attachments = open(folder.path());
        let picture = fs::read(path(&photo(folder.path()))).unwrap();

        let pasted = attachments.pasted(picture).await.unwrap();
        let prepared = attachments.prepare(pasted, true, |_| {}).await.unwrap();

        assert_eq!(prepared.file.name, "image.webp");
        assert_eq!(kept(&folder), 1);
    }

    #[tokio::test]
    async fn a_folder_and_a_file_that_is_gone_are_not_sent() {
        let folder = TempDir::new().unwrap();
        let attachments = open(folder.path());

        for path in [folder.path().to_owned(), folder.path().join("gone.txt")] {
            assert!(
                attachments
                    .prepare(outbound(path), true, |_| {})
                    .await
                    .is_none()
            );
        }
    }

    #[tokio::test]
    async fn a_lighter_film_is_sent_instead() {
        let folder = TempDir::new().unwrap();
        let attachments = Attachments::open(folder.path(), cutter(true)).unwrap();
        let original = film(folder.path());
        let said = RefCell::new(Vec::new());

        let prepared = attachments.prepare(original.clone(), true, |it| said.borrow_mut().push(it));
        let sent = prepared.await.unwrap().file;

        assert_eq!((sent.name.as_str(), sent.size), ("A film.mp4", 1));
        assert_eq!(fs::read(path(&sent)).unwrap(), b"x");
        assert!(path(&original).exists(), "it belongs to somebody");
        assert_eq!(said.take(), [0, 50, 100]);
        attachments.forget(path(&sent));
        assert_eq!(kept(&folder), 0);
    }

    #[tokio::test]
    async fn a_film_that_does_not_get_lighter_is_sent_as_it_is() {
        let folder = TempDir::new().unwrap();
        let attachments = Attachments::open(folder.path(), cutter(false)).unwrap();
        let original = film(folder.path());

        for may_shrink in [true, false] {
            let prepared = attachments.prepare(original.clone(), may_shrink, |_| {});
            let sent = prepared.await.unwrap().file;
            assert_eq!(sent.content, original.content);
            assert_eq!(sent.name, "A film.mov");
        }
        assert_eq!(kept(&folder), 0);
    }

    #[tokio::test]
    async fn whoever_does_not_want_to_wait_for_a_film_leaves_nothing() {
        let folder = TempDir::new().unwrap();
        let never: Lighter = Arc::new(|_, _, _| Box::pin(std::future::pending()));
        let attachments = Attachments::open(folder.path(), never).unwrap();

        let prepared = attachments.prepare(film(folder.path()), true, |_| {});
        let waited = tokio::time::timeout(Duration::from_millis(100), prepared).await;

        assert!(waited.is_err());
        assert_eq!(kept(&folder), 0);
    }
}
