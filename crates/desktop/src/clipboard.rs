//! What somebody copies.

use std::{borrow::Cow, io::Cursor, path::PathBuf, sync::mpsc, thread};

use anyhow::Context;
use arboard::ImageData;
use image::{ImageFormat, RgbaImage};
use tokio::sync::oneshot;

/// More than this are not waiting to be copied.
const WAITING: usize = 8;

/// What somebody copied that is no text.
#[derive(Debug, Default)]
pub(crate) enum Copied {
    #[default]
    Nothing,
    Files(Vec<PathBuf>),
    /// As PNG.
    Picture(Vec<u8>),
}

enum Task {
    /// Somebody wants to know what is there.
    Look(oneshot::Sender<Copied>),
    Text(String),
    /// A picture as a file, and who wants to know whether it worked.
    Picture(Vec<u8>, oneshot::Sender<bool>),
}

/// The clipboard of the system. A thread of its own keeps it: other apps can take a while
/// to let go of it, and on Linux it is empty as soon as nobody holds it.
#[derive(Clone)]
pub(crate) struct Clipboard(mpsc::SyncSender<Task>);

impl Clipboard {
    /// With `is_real` false nothing is ever copied, so that a test takes nothing away from
    /// whoever sits at the computer.
    pub(crate) fn open(is_real: bool) -> anyhow::Result<Self> {
        let (tasks, waiting) = mpsc::sync_channel(WAITING);
        thread::Builder::new()
            .name("clipboard".to_owned())
            .spawn(move || {
                let mut clipboard = None;
                for task in waiting {
                    if !is_real {
                        pretend(task);
                        continue;
                    }
                    let (done, asker) = match task {
                        Task::Look(asker) => {
                            let found = copied(&mut clipboard).unwrap_or_else(|error| {
                                tracing::warn!(%error, "what was copied cannot be read");
                                Copied::Nothing
                            });
                            // Whoever asked can be gone by now.
                            let _ = asker.send(found);
                            continue;
                        }
                        Task::Text(text) => (put_text(&mut clipboard, text), None),
                        Task::Picture(file, asker) => {
                            (put_picture(&mut clipboard, &file), Some(asker))
                        }
                    };
                    if let Err(error) = &done {
                        tracing::warn!(%error, "nothing was copied");
                    }
                    if let Some(asker) = asker {
                        // Whoever asked can be gone by now.
                        let _ = asker.send(done.is_ok());
                    }
                }
            })
            .context("cannot start the thread for the clipboard")?;
        Ok(Self(tasks))
    }

    pub(crate) fn copy(&self, text: String) {
        if self.0.try_send(Task::Text(text)).is_err() {
            tracing::warn!("nothing was copied: the clipboard is busy");
        }
    }

    /// Copies a picture that is there as a file. Returns whether it worked.
    pub(crate) async fn copy_picture(&self, file: Vec<u8>) -> bool {
        let (asker, answer) = oneshot::channel();
        self.0.try_send(Task::Picture(file, asker)).is_ok() && answer.await.unwrap_or(false)
    }

    /// Files or a picture that somebody copied. Text is not for this.
    pub(crate) async fn copied(&self) -> Copied {
        let (asker, answer) = oneshot::channel();
        if self.0.try_send(Task::Look(asker)).is_err() {
            return Copied::Nothing;
        }
        answer.await.unwrap_or_default()
    }
}

fn pretend(task: Task) {
    match task {
        Task::Look(asker) => drop(asker.send(Copied::Nothing)),
        Task::Text(text) => println!("copied: {text}"),
        Task::Picture(_, asker) => drop(asker.send(true)),
    }
}

/// The system can take it away while nobody uses it, so it is opened again if it has to be.
fn opened(clipboard: &mut Option<arboard::Clipboard>) -> anyhow::Result<&mut arboard::Clipboard> {
    if clipboard.is_none() {
        *clipboard = Some(arboard::Clipboard::new()?);
    }
    clipboard.as_mut().context("there is no clipboard")
}

/// What is there, if it is no text. A picture beside a text is a drawing of it, which nobody
/// means who pastes into a message.
fn copied(clipboard: &mut Option<arboard::Clipboard>) -> anyhow::Result<Copied> {
    use arboard::Error::ContentNotAvailable;
    let clipboard = opened(clipboard)?;
    match clipboard.get().file_list() {
        Ok(files) if !files.is_empty() => return Ok(Copied::Files(files)),
        Ok(_) | Err(ContentNotAvailable) => {}
        Err(error) => return Err(error.into()),
    }
    if clipboard.get().text().is_ok_and(|text| !text.is_empty()) {
        return Ok(Copied::Nothing);
    }
    let picture = match clipboard.get().image() {
        Ok(picture) => picture,
        Err(ContentNotAvailable) => return Ok(Copied::Nothing),
        Err(error) => return Err(error.into()),
    };
    let (width, height) = (picture.width.try_into()?, picture.height.try_into()?);
    let picture = RgbaImage::from_raw(width, height, picture.bytes.into_owned())
        .context("it has fewer pixels than it says")?;
    let mut file = Cursor::new(Vec::new());
    picture.write_to(&mut file, ImageFormat::Png)?;
    Ok(Copied::Picture(file.into_inner()))
}

fn put_text(clipboard: &mut Option<arboard::Clipboard>, text: String) -> anyhow::Result<()> {
    Ok(opened(clipboard)?.set_text(text)?)
}

fn put_picture(clipboard: &mut Option<arboard::Clipboard>, file: &[u8]) -> anyhow::Result<()> {
    let picture = image::load_from_memory(file)?.into_rgba8();
    Ok(opened(clipboard)?.set_image(ImageData {
        width: picture.width() as usize,
        height: picture.height() as usize,
        bytes: Cow::Owned(picture.into_raw()),
    })?)
}
