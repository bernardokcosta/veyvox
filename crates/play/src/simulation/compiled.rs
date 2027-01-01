//! Compiles the rules of a game once, and not for every room in which they are played.

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::Result;
use parking_lot::Mutex;
use wasmtime::{Engine, Module};

/// How many are kept. Each is a few megabytes.
const KEPT: usize = 8;

/// What was compiled, the last used at the end.
#[derive(Default)]
pub(super) struct Compiled(Mutex<Vec<(Mark, Module)>>);

/// Says whether a file is still the one that was compiled: a broken version of a game is
/// replaced by a good one with the same path.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    path: PathBuf,
    length: u64,
    changed: Option<SystemTime>,
}

impl Mark {
    fn of(path: &Path) -> Result<Self> {
        let file = fs::metadata(path)?;
        Ok(Self {
            path: path.to_owned(),
            length: file.len(),
            changed: file.modified().ok(),
        })
    }
}

impl Compiled {
    /// The module in a file. Whoever asks while another one compiles the same does it as
    /// well, which is rare and only costs time.
    pub(super) fn get(&self, engine: &Engine, path: &Path) -> Result<Module> {
        let mark = Mark::of(path)?;
        {
            let mut kept = self.0.lock();
            if let Some(at) = kept.iter().position(|(other, _)| *other == mark) {
                let found = kept.remove(at);
                let module = found.1.clone();
                kept.push(found);
                return Ok(module);
            }
        }

        let module = Module::from_file(engine, path)?;
        let mut kept = self.0.lock();
        kept.retain(|(other, _)| other.path != mark.path);
        if kept.len() >= KEPT {
            kept.remove(0);
        }
        kept.push((mark, module.clone()));
        Ok(module)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::write(path, wat::parse_str(text).unwrap()).unwrap();
    }

    #[test]
    fn a_file_is_compiled_again_only_if_it_is_another_one() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rules.wasm");
        let (engine, compiled) = (Engine::default(), Compiled::default());
        let exports = |module: &Module| module.exports().len();
        write(&path, "(module)");

        let first = compiled.get(&engine, &path).unwrap();
        let same = compiled.get(&engine, &path).unwrap();
        write(&path, "(module (memory (export \"memory\") 1))");
        let other = compiled.get(&engine, &path).unwrap();

        assert_eq!(first.image_range(), same.image_range());
        assert_eq!((exports(&first), exports(&other)), (0, 1));
        assert_eq!(compiled.0.lock().len(), 1);
    }

    #[test]
    fn only_the_last_ones_are_kept() {
        let directory = tempfile::tempdir().unwrap();
        let (engine, compiled) = (Engine::default(), Compiled::default());
        for number in 0..=KEPT {
            let path = directory.path().join(format!("{number}.wasm"));
            write(&path, "(module)");
            compiled.get(&engine, &path).unwrap();
        }

        let kept = compiled.0.lock();
        assert_eq!(kept.len(), KEPT);
        assert!(kept.iter().all(|(mark, _)| !mark.path.ends_with("0.wasm")));
    }
}
