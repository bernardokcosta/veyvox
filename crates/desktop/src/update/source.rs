//! Where releases are, and how their files get here.

use std::{
    io::{ErrorKind, SeekFrom},
    path::Path,
    time::Duration,
};

use reqwest::{
    Client, Response, StatusCode, Url,
    header::{CONTENT_RANGE, RANGE},
    redirect::Policy,
};
use sha2::{Digest as _, Sha256};
use tokio::{
    fs::{self, File, OpenOptions},
    io::{AsyncSeekExt as _, AsyncWriteExt as _},
    sync::watch,
    task::spawn_blocking,
    time::sleep,
};
use veyvox_update::{Digest, Key, MANIFEST, Manifest, Package, SIGNATURE, Version};

use super::{
    store::{Store, digest},
    trouble::Trouble,
};

/// The newest release that is no beta. Its files are below this.
pub(super) const RELEASES: &str =
    "https://github.com/bernardokcosta/veyvox/releases/latest/download/";

/// Tells of every release, betas too. It is a page for programs, without the limit that the API
/// of GitHub has for each address.
pub(super) const FEED: &str = "https://github.com/bernardokcosta/veyvox/releases.atom";
/// What comes before the version in an address of it.
const TAG: &str = "/releases/tag/v";
/// It has the notes of ten releases.
const LARGEST_FEED: u64 = 4 * 1024 * 1024;

/// A list has a few packages, and a signature is short.
const LARGEST_LIST: u64 = 256 * 1024;
const LARGEST_SIGNATURE: u64 = 1024;
/// Several times what the app has. Whoever signs more made a mistake.
const LARGEST_PACKAGE: u64 = 1024 * 1024 * 1024;

const MOST_REDIRECTS: usize = 5;
const CONNECT: Duration = Duration::from_secs(15);
/// Nothing at all arrived for this long.
const SILENCE: Duration = Duration::from_secs(30);
/// For a whole list, which is small.
const LIST: Duration = Duration::from_mins(1);
/// How often to go on with a package without a single new byte in between.
const TRIES: u32 = 5;
/// Before going on. Doubles each time.
const FIRST_WAIT: Duration = Duration::from_secs(1);
/// How often to try to remove a file, for a second and a half altogether.
const TRIES_TO_REMOVE: u32 = 8;
/// Before trying to remove it again. Doubles each time.
const FIRST_WAIT_TO_REMOVE: Duration = Duration::from_millis(12);

/// What there is to know about the newest release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Release {
    /// Signed by who makes them.
    Signed(Manifest),
    /// Without a key nobody can tell who wrote it. It is only good to say that there is
    /// something: what is shown is a number, and the page with the releases is always the same.
    Rumour(Version),
    /// It has no list: it is from before there were any, and so older than this app.
    Unlisted,
}

/// The place with the releases.
#[derive(Debug, Clone)]
pub(super) struct Source {
    http: Client,
    address: Url,
    first_wait: Duration,
}

impl Source {
    /// Takes files from below `address`. Its last letter has to be a `/`.
    pub(super) fn new(address: Url) -> reqwest::Result<Self> {
        veyvox_client::link::prepare_encryption();
        let home = address.clone();
        let http = Client::builder()
            .redirect(Policy::custom(move |attempt| {
                if attempt.previous().len() > MOST_REDIRECTS {
                    attempt.error("too many other places")
                } else if !is_safe(attempt.url(), &home) {
                    attempt.error("a place without encryption")
                } else {
                    attempt.follow()
                }
            }))
            .referer(false)
            // A part of a file that was packed for the way is a part of nothing.
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .connect_timeout(CONNECT)
            .read_timeout(SILENCE)
            .user_agent(concat!("Veyvox/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            address,
            first_wait: FIRST_WAIT,
        })
    }

    /// The newest version that a feed tells of. Nobody signed that: it only says where to look,
    /// and the list there has to be signed.
    pub(super) async fn newest(&self, feed: Url) -> Result<Option<Version>, Trouble> {
        let text = self.get(feed, LARGEST_FEED).await?;
        Ok(versions(&String::from_utf8_lossy(&text)).max())
    }

    /// The same, with the files of another release.
    pub(super) fn at(&self, address: Url) -> Self {
        Self {
            address,
            ..self.clone()
        }
    }

    /// Reads what the newest release has.
    pub(super) async fn release(&self, key: Option<&Key>) -> Result<Release, Trouble> {
        let list = match self.small(MANIFEST, LARGEST_LIST).await {
            Err(Trouble::Status(status)) if status == StatusCode::NOT_FOUND => {
                return Ok(Release::Unlisted);
            }
            list => list?,
        };
        let Some(key) = key else {
            let list: Manifest =
                serde_json::from_slice(&list).map_err(|_| veyvox_update::Forged::List)?;
            return Ok(Release::Rumour(list.version));
        };
        let signature = self.small(SIGNATURE, LARGEST_SIGNATURE).await?;
        let signature =
            std::str::from_utf8(&signature).map_err(|_| veyvox_update::Forged::Signature)?;
        Ok(Release::Signed(Manifest::open(key, &list, signature)?))
    }

    async fn small(&self, name: &str, most: u64) -> Result<Vec<u8>, Trouble> {
        self.get(self.file(name), most).await
    }

    async fn get(&self, address: Url, most: u64) -> Result<Vec<u8>, Trouble> {
        let mut answer = self.http.get(address).timeout(LIST).send().await?;
        if answer.status() != StatusCode::OK {
            return Err(Trouble::Status(answer.status().as_u16()));
        }
        let mut whole = Vec::new();
        while let Some(chunk) = answer.chunk().await? {
            if (whole.len() + chunk.len()) as u64 > most {
                return Err(Trouble::TooLarge);
            }
            whole.extend_from_slice(&chunk);
        }
        Ok(whole)
    }

    /// The names of files are no paths, so they cannot lead anywhere else.
    fn file(&self, name: &str) -> Url {
        let mut address = self.address.clone();
        if let Ok(mut path) = address.path_segments_mut() {
            path.pop_if_empty().push(name);
        }
        address
    }

    /// Brings a package into the store, where nothing else is after that. It goes on where it
    /// was when the connection broke, also after a new start of the app. `received` hears how
    /// much is here.
    pub(super) async fn load(
        &self,
        package: &Package,
        store: &Store,
        received: &watch::Sender<u64>,
    ) -> Result<(), Trouble> {
        if package.size > LARGEST_PACKAGE {
            return Err(Trouble::TooLarge);
        }
        let is_here = spawn_blocking({
            let (package, store) = (package.clone(), store.clone());
            move || {
                store.keep_only(Some(&package));
                std::fs::create_dir_all(store.folder()).map(|()| store.take(&package).is_ok())
            }
        });
        if is_here.await.map_err(std::io::Error::other)?? {
            return Ok(());
        }

        let part = store.part(package);
        let mut tries = 0;
        let mut wait = self.first_wait;
        loop {
            let before = length(&part).await;
            let trouble = match self.go_on(package, &part, received).await {
                Ok(()) => {
                    fs::rename(&part, store.whole(package)).await?;
                    return Ok(());
                }
                Err(trouble) => trouble,
            };
            tracing::info!(error = %trouble, "a new version is not here yet");
            if !trouble.keeps_part() {
                remove(&part).await?;
            }
            // What was here from before can have been the beginning of something else.
            if matches!(trouble, Trouble::Damaged) && before > 0 {
                continue;
            }
            if !trouble.may_pass() {
                return Err(trouble);
            }
            if length(&part).await > before {
                (tries, wait) = (0, self.first_wait);
            }
            tries += 1;
            if tries >= TRIES {
                return Err(trouble);
            }
            sleep(wait).await;
            wait *= 2;
        }
    }

    /// Asks for what is missing, and makes sure that the whole is the right file.
    async fn go_on(
        &self,
        package: &Package,
        path: &Path,
        received: &watch::Sender<u64>,
    ) -> Result<(), Trouble> {
        let mut part = Part::open(path).await?;
        if part.length > package.size {
            return Err(Trouble::Damaged);
        }
        if part.length < package.size {
            let mut answer = self.rest(package, part.length).await?;
            if answer.status() == StatusCode::OK {
                // It only gives the whole.
                part.start_over().await?;
            }
            received.send_replace(part.length);
            while let Some(chunk) = answer.chunk().await? {
                if part.length + chunk.len() as u64 > package.size {
                    return Err(Trouble::TooLarge);
                }
                part.add(&chunk).await?;
                received.send_replace(part.length);
            }
        }
        let is_whole = part.length == package.size;
        let digest = part.finish().await?;
        if !is_whole {
            return Err(Trouble::CutOff);
        }
        if digest != package.sha256 {
            return Err(Trouble::Damaged);
        }
        Ok(())
    }

    async fn rest(&self, package: &Package, from: u64) -> Result<Response, Trouble> {
        let mut question = self.http.get(self.file(&package.name));
        if from > 0 {
            question = question.header(RANGE, format!("bytes={from}-"));
        }
        let answer = question.send().await?;
        match answer.status() {
            StatusCode::OK => Ok(answer),
            StatusCode::PARTIAL_CONTENT if from > 0 && begins_at(&answer, from) => Ok(answer),
            StatusCode::PARTIAL_CONTENT => Err(Trouble::Damaged),
            // There is nothing after what is here, so what is here is something else.
            StatusCode::RANGE_NOT_SATISFIABLE if from > 0 => Err(Trouble::Damaged),
            status => Err(Trouble::Status(status.as_u16())),
        }
    }
}

/// Removes a file. A virus scanner may hold for a moment what was only just written.
async fn remove(path: &Path) -> std::io::Result<()> {
    let mut wait = FIRST_WAIT_TO_REMOVE;
    for _ in 1..TRIES_TO_REMOVE {
        match fs::remove_file(path).await {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) => sleep(wait).await,
            Ok(()) => return Ok(()),
        }
        wait *= 2;
    }
    fs::remove_file(path).await
}

/// Every version whose address is in a text.
fn versions(text: &str) -> impl Iterator<Item = Version> {
    text.split(TAG).skip(1).filter_map(|rest| {
        let is_over =
            |letter: char| !letter.is_ascii_alphanumeric() && !matches!(letter, '.' | '-');
        rest.split(is_over).next()?.parse().ok()
    })
}

/// Everything goes over an encrypted connection. The address this began with is the only
/// other one, and in a release it is encrypted too.
fn is_safe(address: &Url, home: &Url) -> bool {
    address.scheme() == "https" || address.origin() == home.origin()
}

fn begins_at(answer: &Response, from: u64) -> bool {
    answer
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|range| range.to_str().ok())
        .is_some_and(|range| range.starts_with(&format!("bytes {from}-")))
}

/// The beginning of a package on the disk.
struct Part {
    file: File,
    length: u64,
    hasher: Sha256,
}

impl Part {
    /// Reads what is there already.
    async fn open(path: &Path) -> Result<Self, Trouble> {
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)
            .await?
            .into_std()
            .await;
        let (file, hasher) = spawn_blocking(move || {
            let hasher = digest(&mut file)?;
            std::io::Result::Ok((file, hasher))
        })
        .await
        .map_err(std::io::Error::other)??;
        let length = file.metadata()?.len();
        Ok(Self {
            file: File::from_std(file),
            length,
            hasher,
        })
    }

    async fn start_over(&mut self) -> Result<(), Trouble> {
        self.file.set_len(0).await?;
        self.file.seek(SeekFrom::Start(0)).await?;
        self.length = 0;
        self.hasher = Sha256::new();
        Ok(())
    }

    async fn add(&mut self, chunk: &[u8]) -> Result<(), Trouble> {
        self.file.write_all(chunk).await?;
        self.hasher.update(chunk);
        self.length += chunk.len() as u64;
        Ok(())
    }

    /// Everything is on the disk after this, also when the power goes.
    async fn finish(mut self) -> Result<Digest, Trouble> {
        self.file.flush().await?;
        self.file.sync_all().await?;
        Ok(Digest::from(<[u8; 32]>::from(self.hasher.finalize())))
    }
}

/// Of what is there.
async fn length(path: &Path) -> u64 {
    fs::metadata(path).await.map_or(0, |file| file.len())
}

#[cfg(test)]
mod tests;
