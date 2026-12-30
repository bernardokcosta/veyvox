//! Files of the phone. Android gives an app no paths to those of others, so Java copies them
//! to where this one can read them, and takes away what somebody saves.

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use tokio::sync::Notify;
use veyvox_client::files::{Outbound, Place};
use veyvox_java::{FileThere, HandedThere, Permission, Question, bridge};
use veyvox_native::{
    attachments::{self, Attachments},
    inbox::Calls,
};
use veyvox_ui::{Call, Handed, Wanted};

use crate::names::safe;

/// Everything below it is there until it arrived where somebody wants it.
const DOWNLOADS: &str = "downloads";
/// `SharedFiles.java` lets other apps read what is in it.
const SHARED: &str = "shared";

/// Lets somebody choose files, and says where they are now.
pub(crate) async fn choose(attachments: Attachments, wanted: Option<Wanted>) -> Vec<Outbound> {
    let types: &[&str] = match wanted {
        None => &["*/*"],
        Some(Wanted::Picture) => &["image/png", "image/jpeg", "image/webp", "image/gif"],
        Some(Wanted::Sound) => &["audio/*", "video/webm", "application/ogg"],
    };
    copied_here(attachments, move |folder| {
        bridge::ask(&Question::ChooseFiles {
            folder,
            types,
            many: wanted.is_none(),
        })
    })
    .await
}

/// The files and pictures that somebody copied.
pub(crate) async fn copied(attachments: Attachments) -> Vec<Outbound> {
    copied_here(attachments, |folder| {
        bridge::ask(&Question::CopiedFiles { folder })
    })
    .await
}

/// Asks where it shall go whenever another app hands something over.
pub(crate) async fn hand_over(attachments: Attachments, handed: Arc<Notify>, calls: Calls) {
    loop {
        handed.notified().await;
        let folder = attachments.clone();
        let there = attachments::done(move || {
            let question = Question::Handed {
                folder: folder.folder(),
            };
            Ok(bridge::ask::<HandedThere>(&question))
        });
        let Some(HandedThere { text, files }) = there.await.flatten() else {
            continue;
        };
        let files: Vec<_> = files.into_iter().map(outbound).collect();
        if !text.is_empty() || !files.is_empty() {
            calls.tell(Call::Handed(Handed { text, files }));
        }
    }
}

async fn copied_here(
    attachments: Attachments,
    ask: impl FnOnce(&Path) -> Option<Vec<FileThere>> + Send + 'static,
) -> Vec<Outbound> {
    let there = attachments::done(move || {
        let there = ask(attachments.folder()).unwrap_or_default();
        Ok(there.into_iter().map(outbound).collect())
    });
    there.await.unwrap_or_default()
}

fn outbound(file: FileThere) -> Outbound {
    Outbound {
        name: file.name,
        size: std::fs::metadata(&file.path).map_or(0, |about| about.len()),
        content: veyvox_client::files::Content::File(file.path.into()),
    }
}

/// Where a file with this name is written until it is whole. `None` if it cannot be saved.
pub(crate) async fn place(spare: PathBuf, name: String) -> Option<Place> {
    let made = attachments::done(move || {
        // Only Android 9 asks for it, and only then nothing can be saved without it.
        let may_save: Option<bool> = bridge::ask(&Question::Allow {
            permission: Permission::Storage,
        });
        if may_save != Some(true) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let folder = spare.join(DOWNLOADS);
        std::fs::create_dir_all(&folder)?;
        let own = tempfile::Builder::new()
            .prefix("")
            .tempdir_in(folder)?
            .keep();
        Ok(Place::from(own.join(safe(&name))))
    });
    made.await
}

/// Moves a file that is whole to where downloads are.
pub(crate) async fn deliver(place: Place) -> bool {
    let moved = attachments::done(move || {
        let name = place.name().unwrap_or_default();
        let question = Question::SaveFile {
            path: place.path(),
            name: &name,
        };
        let is_there = bridge::ask(&question) == Some(true);
        if is_there && let Some(folder) = place.path().parent() {
            // Nothing is in it any more.
            let _ = std::fs::remove_dir(folder);
        }
        Ok(is_there)
    });
    moved.await.unwrap_or(false)
}

/// Copies a picture, so that other apps can have it too.
pub(crate) async fn copy_picture(spare: PathBuf, picture: Vec<u8>) -> bool {
    let copied = attachments::done(move || {
        let folder = spare.join(SHARED);
        // The one that was copied before is copied no more.
        match std::fs::remove_dir_all(&folder) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => std::fs::create_dir_all(&folder)?,
        }
        let look = veyvox_images::look(io::Cursor::new(&picture)).map_err(io::Error::other)?;
        let ending = look.format.extensions_str().first().copied();
        let path = folder.join(format!("image.{}", ending.unwrap_or("png")));
        std::fs::write(&path, picture)?;
        bridge::order(&Question::CopyPicture { path: &path });
        Ok(())
    });
    copied.await.is_some()
}
