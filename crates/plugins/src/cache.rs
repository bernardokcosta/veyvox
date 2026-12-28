//! Keeps what was compiled, so that the next start does not have to.
//!
//! Compiling a large module takes seconds. The compiler can use what it made for each
//! function before, if somebody keeps it. All of a module goes into one file, with a
//! checksum: a file that was cut off must not become code.

use std::{
    borrow::Cow,
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use wasmtime::CacheStore;

const CHECKSUM: usize = 32;

/// What is known about the module that is compiled right now.
#[derive(Debug, Default)]
pub(crate) struct Compiled(Mutex<Functions>);

#[derive(Debug, Default)]
struct Functions {
    known: HashMap<Vec<u8>, Vec<u8>>,
    is_changed: bool,
}

impl CacheStore for Compiled {
    fn get(&self, key: &[u8]) -> Option<Cow<'_, [u8]>> {
        self.0.lock().known.get(key).cloned().map(Cow::Owned)
    }

    fn insert(&self, key: &[u8], value: Vec<u8>) -> bool {
        let mut functions = self.0.lock();
        functions.known.insert(key.to_owned(), value);
        functions.is_changed = true;
        true
    }
}

impl Compiled {
    /// Starts from what is in the file, or from nothing if it cannot be used.
    pub(crate) fn load(&self, path: Option<&Path>) {
        let known = path
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| unpack(&bytes))
            .unwrap_or_default();
        *self.0.lock() = Functions {
            known,
            is_changed: false,
        };
    }

    /// Writes down what is new, and forgets all of it.
    pub(crate) fn store(&self, path: Option<&Path>) -> io::Result<()> {
        let functions = std::mem::take(&mut *self.0.lock());
        let Some(path) = path.filter(|_| functions.is_changed) else {
            return Ok(());
        };

        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)?;
        }
        let unfinished: PathBuf = path.with_extension("tmp");
        fs::write(&unfinished, pack(&functions.known))?;
        fs::rename(unfinished, path)?;
        forget_older(path)
    }
}

/// Removes what was compiled for the module in earlier versions.
fn forget_older(path: &Path) -> io::Result<()> {
    let Some(directory) = path.parent() else {
        return Ok(());
    };
    for file in fs::read_dir(directory)? {
        let other = file?.path();
        if other != path && other.extension() == path.extension() {
            fs::remove_file(other)?;
        }
    }
    Ok(())
}

fn pack(functions: &HashMap<Vec<u8>, Vec<u8>>) -> Vec<u8> {
    let mut bytes = vec![0; CHECKSUM];
    for part in functions.iter().flat_map(|(key, value)| [key, value]) {
        bytes.extend((part.len() as u64).to_le_bytes());
        bytes.extend(part);
    }
    let checksum = Sha256::digest(&bytes[CHECKSUM..]);
    bytes[..CHECKSUM].copy_from_slice(&checksum);
    bytes
}

fn unpack(bytes: &[u8]) -> Option<HashMap<Vec<u8>, Vec<u8>>> {
    let (checksum, mut rest) = bytes.split_at_checked(CHECKSUM)?;
    if Sha256::digest(rest).as_slice() != checksum {
        return None;
    }

    let mut functions = HashMap::new();
    while !rest.is_empty() {
        let (key, after_key) = part(rest)?;
        let (value, after_value) = part(after_key)?;
        functions.insert(key.to_owned(), value.to_owned());
        rest = after_value;
    }
    Some(functions)
}

fn part(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = bytes.split_first_chunk::<8>()?;
    rest.split_at_checked(usize::try_from(u64::from_le_bytes(*length)).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_compiled_is_there_the_next_time() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("made/new.compiled");
        let old = directory.path().join("made/old.compiled");
        fs::create_dir(directory.path().join("made")).unwrap();
        fs::write(&old, "old").unwrap();
        let compiled = Compiled::default();
        compiled.insert(b"add", b"code".to_vec());
        compiled.insert(b"empty", Vec::new());
        compiled.store(Some(&path)).unwrap();

        assert!(!old.exists());
        assert!(compiled.get(b"add").is_none());
        compiled.load(Some(&path));
        assert_eq!(compiled.get(b"add").as_deref(), Some(&b"code"[..]));
        assert_eq!(compiled.get(b"empty").as_deref(), Some(&b""[..]));
    }

    #[test]
    fn a_damaged_file_is_not_used() {
        let whole = pack(&HashMap::from([(b"add".to_vec(), b"code".to_vec())]));
        let mut changed = whole.clone();
        if let Some(last) = changed.last_mut() {
            *last ^= 1;
        }

        assert!(unpack(&whole).is_some());
        assert!(unpack(&changed).is_none());
        assert!(unpack(&whole[..whole.len() - 1]).is_none());
        assert!(unpack(b"").is_none());
    }
}
