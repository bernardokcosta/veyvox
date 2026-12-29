//! The files of a page, before they are written.

use std::{collections::BTreeMap, fmt::Write as _, fs, io::Write as _, path::Path};

use anyhow::{Context as _, Result, ensure};
use brotli::enc::BrotliEncoderParams;
use flate2::{Compression, write::GzEncoder};
use sha2::{Digest as _, Sha256};

/// Files that get smaller. The others are packed already.
const TEXTS: [&str; 6] = ["css", "html", "js", "json", "wasm", "webmanifest"];
/// Bytes of a hash that are in a name.
const SHORT: usize = 6;

/// Names, with `/` between folders, and what is in them.
#[derive(Default)]
pub(crate) struct Files(BTreeMap<String, Vec<u8>>);

impl Files {
    pub(crate) fn add(&mut self, name: &str, content: impl Into<Vec<u8>>) {
        self.0.insert(name.to_owned(), content.into());
    }

    pub(crate) fn remove(&mut self, name: &str) {
        self.0.remove(name);
    }

    /// Puts others into a folder.
    pub(crate) fn add_below(&mut self, folder: &str, others: Self) {
        for (name, content) in others.0 {
            self.0.insert(format!("{folder}/{name}"), content);
        }
    }

    /// Reads everything in a folder of the computer.
    pub(crate) fn add_folder(&mut self, folder: &Path) -> Result<()> {
        let entries = fs::read_dir(folder).with_context(|| folder.display().to_string())?;
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type()?.is_dir() {
                let mut below = Self::default();
                below.add_folder(&entry.path())?;
                self.add_below(&name, below);
            } else {
                self.0.insert(name, fs::read(entry.path())?);
            }
        }
        Ok(())
    }

    /// Changes something in every script that has it. One must.
    pub(crate) fn change(&mut self, old: &str, new: &str) -> Result<()> {
        let mut is_found = false;
        for (name, content) in &mut self.0 {
            let is_script = Path::new(name).extension().is_some_and(|it| it == "js");
            if is_script
                && let Ok(text) = std::str::from_utf8(content)
                && text.contains(old)
            {
                *content = text.replace(old, new).into_bytes();
                is_found = true;
            }
        }
        ensure!(is_found, "no script has what is to be changed: {old}");
        Ok(())
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    #[cfg(test)]
    pub(crate) fn text(&self, name: &str) -> Option<&str> {
        str::from_utf8(self.0.get(name)?).ok()
    }

    /// Says what is in all of them: another content is another version.
    pub(crate) fn version(&self) -> String {
        let mut hash = Sha256::new();
        for (name, content) in &self.0 {
            // The lengths keep one from flowing into the next.
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name);
            hash.update((content.len() as u64).to_le_bytes());
            hash.update(content);
        }
        let hash = hash.finalize();
        let mut name = String::new();
        for byte in hash.iter().take(SHORT) {
            // A text takes everything.
            let _ = write!(name, "{byte:02x}");
        }
        name
    }

    /// Writes them. `packed` puts smaller ones next to them, for browsers that can unpack.
    pub(crate) fn write(&self, folder: &Path, packed: bool) -> Result<()> {
        for (name, content) in &self.0 {
            let path = folder.join(name);
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::write(&path, content).with_context(|| path.display().to_string())?;
            let extension = path.extension().and_then(|it| it.to_str());
            if !packed || !extension.is_some_and(|it| TEXTS.contains(&it)) {
                continue;
            }
            for (ending, packed) in [("br", brotli(content)?), ("gz", gzip(content)?)] {
                let path = folder.join(format!("{name}.{ending}"));
                fs::write(&path, packed).with_context(|| path.display().to_string())?;
            }
        }
        Ok(())
    }
}

fn brotli(content: &[u8]) -> Result<Vec<u8>> {
    let wish = BrotliEncoderParams {
        quality: 11,
        lgwin: 24,
        size_hint: content.len(),
        ..Default::default()
    };
    let mut packed = Vec::new();
    brotli::BrotliCompress(&mut &*content, &mut packed, &wish)?;
    Ok(packed)
}

fn gzip(content: &[u8]) -> Result<Vec<u8>> {
    let mut packed = GzEncoder::new(Vec::new(), Compression::best());
    packed.write_all(content)?;
    Ok(packed.finish()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_made_in_every_script_or_is_an_error() {
        let mut files = Files::default();
        files.add("a.js", "let a = 1;");
        files.add("b/c.js", "let b = 1; let a = 2;");
        files.add("d.json", "let a");

        files.change("let a", "const a").unwrap();
        assert_eq!(files.text("a.js"), Some("const a = 1;"));
        assert_eq!(files.text("b/c.js"), Some("let b = 1; const a = 2;"));
        assert_eq!(files.text("d.json"), Some("let a"));
        assert!(files.change("let a", "const a").is_err());
    }

    #[test]
    fn a_name_and_its_content_do_not_flow_into_each_other() {
        let version = |name: &str, content: &str| {
            let mut files = Files::default();
            files.add(name, content);
            files.version()
        };

        assert_eq!(version("a", "bc").len(), SHORT * 2);
        assert_ne!(version("a", "bc"), version("ab", "c"));
    }

    #[test]
    fn texts_are_also_there_packed() {
        let folder = tempfile::tempdir().unwrap();
        let mut files = Files::default();
        files.add("assets/1/page.js", "let a = 1;".repeat(100));
        files.add("icons/logo.png", "picture");
        files.write(folder.path(), true).unwrap();

        let packed = fs::read(folder.path().join("assets/1/page.js.br")).unwrap();
        let mut unpacked = Vec::new();
        brotli::BrotliDecompress(&mut &*packed, &mut unpacked).unwrap();
        assert_eq!(unpacked, "let a = 1;".repeat(100).as_bytes());
        assert!(folder.path().join("assets/1/page.js.gz").exists());
        assert!(!folder.path().join("icons/logo.png.br").exists());
    }

    #[test]
    fn a_folder_is_read_with_all_that_is_in_it() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("snippets")).unwrap();
        fs::write(folder.path().join("snippets/a.js"), "a").unwrap();
        let mut files = Files::default();
        files.add_folder(folder.path()).unwrap();

        assert_eq!(files.names().collect::<Vec<_>>(), ["snippets/a.js"]);
    }
}
