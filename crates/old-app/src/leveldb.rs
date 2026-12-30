//! Reads a small `LevelDB`, the kind of database in which Chromium keeps `localStorage`.
//!
//! Only reading, and everything at once: files are read into memory and never opened for
//! writing. It is not much more than unpacking three kinds of files:
//!
//! - `MANIFEST` says which other files count, `CURRENT` which manifest does.
//! - `*.log` has the last changes, in the order in which they came.
//! - `*.ldb` has older ones, sorted and packed.
//!
//! Every change has a number, and the highest number of a key wins.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
};

/// More than Chromium lets all pages of the app keep together.
const LARGEST_FILE: u64 = 64 * 1024 * 1024;
/// Records in a log do not cross these borders.
const BLOCK: usize = 32 * 1024;
const RECORD_HEAD: usize = 7;
/// Kind and checksum behind a block of a table.
const BLOCK_TAIL: usize = 5;
const FOOTER: usize = 48;
const MAGIC: u64 = 0xdb47_7524_8b80_fb57;

/// Why there is nothing to read. It says nothing about what is in the files.
#[derive(Debug, thiserror::Error)]
pub enum LevelDbError {
    /// A file is not there or cannot be read.
    #[error("a file cannot be read: {0}")]
    File(#[from] io::Error),
    /// A file is not what it should be.
    #[error("{0} is damaged")]
    Damaged(&'static str),
}

type Result<T> = std::result::Result<T, LevelDbError>;
/// The last value of each key, and the number of the change. `None` was deleted.
type Changes = BTreeMap<Vec<u8>, (u64, Option<Vec<u8>>)>;

/// Everything in the database in `folder`.
///
/// # Errors
///
/// [`LevelDbError`] if a file that counts is missing or damaged.
pub fn read(folder: &Path) -> Result<BTreeMap<Vec<u8>, Vec<u8>>> {
    let current = String::from_utf8(file(&folder.join("CURRENT"))?)
        .map_err(|_| LevelDbError::Damaged("CURRENT"))?;
    let manifest = current.trim();
    let is_name = manifest
        .strip_prefix("MANIFEST-")
        .is_some_and(|number| number.bytes().all(|it| it.is_ascii_digit()));
    if !is_name {
        return Err(LevelDbError::Damaged("CURRENT"));
    }

    let version = Version::read(&file(&folder.join(manifest))?)?;
    let mut changes = Changes::new();
    for number in &version.tables {
        let table = file(&folder.join(format!("{number:06}.ldb")))
            .or_else(|_| file(&folder.join(format!("{number:06}.sst"))))?;
        read_table(&table, &mut changes)?;
    }
    for log in logs(folder, version.oldest_log)? {
        read_log(&file(&log)?, &mut changes)?;
    }
    let kept = changes
        .into_iter()
        .filter_map(|(key, (_, value))| value.map(|value| (key, value)));
    Ok(kept.collect())
}

fn file(path: &Path) -> Result<Vec<u8>> {
    if fs::metadata(path)?.len() > LARGEST_FILE {
        return Err(io::Error::other("it is far too large").into());
    }
    Ok(fs::read(path)?)
}

/// The logs that are not in a table yet, the oldest first.
fn logs(folder: &Path, oldest: u64) -> Result<Vec<std::path::PathBuf>> {
    let mut logs = BTreeMap::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let is_log = path.extension().is_some_and(|it| it == "log");
        let number = path.file_stem().and_then(|it| it.to_str()?.parse().ok());
        if let Some(number) = number.filter(|it: &u64| is_log && *it >= oldest) {
            logs.insert(number, path);
        }
    }
    Ok(logs.into_values().collect())
}

/// Which files count.
#[derive(Default)]
struct Version {
    tables: BTreeSet<u64>,
    oldest_log: u64,
}

impl Version {
    fn read(manifest: &[u8]) -> Result<Self> {
        let mut version = Self::default();
        for record in records(manifest) {
            version
                .change(&mut Bytes(&record))
                .ok_or(LevelDbError::Damaged("the manifest"))?;
        }
        Ok(version)
    }

    fn change(&mut self, edit: &mut Bytes<'_>) -> Option<()> {
        while !edit.0.is_empty() {
            match edit.number()? {
                // The name of the order of the keys.
                1 => drop(edit.text()?),
                2 => self.oldest_log = edit.number()?,
                // The next file, the last change, and the log before.
                3 | 4 | 9 => drop(edit.number()?),
                // Where the last clean-up ended.
                5 => {
                    edit.number()?;
                    edit.text()?;
                }
                6 => {
                    edit.number()?;
                    self.tables.remove(&edit.number()?);
                }
                7 => {
                    edit.number()?;
                    self.tables.insert(edit.number()?);
                    edit.number()?;
                    edit.text()?;
                    edit.text()?;
                }
                _ => return None,
            }
        }
        Some(())
    }
}

/// What is in a log, whole records only. It ends at the first one that is not: that is what
/// a program leaves that ended while it wrote.
fn records(log: &[u8]) -> Vec<Vec<u8>> {
    const WHOLE: u8 = 1;
    const FIRST: u8 = 2;
    const MIDDLE: u8 = 3;
    const LAST: u8 = 4;

    let mut records = Vec::new();
    let mut begun: Option<Vec<u8>> = None;
    for block in log.chunks(BLOCK) {
        let mut rest = Bytes(block);
        while rest.0.len() >= RECORD_HEAD {
            let Some((sum, length, kind)) = head(&mut rest) else {
                return records;
            };
            // Space that was kept and never used.
            if kind == 0 && length == 0 {
                break;
            }
            let Some(part) = rest.take(length) else {
                return records;
            };
            if checksum(&[&[kind], part]) != sum {
                return records;
            }
            match (kind, begun.as_mut()) {
                (WHOLE, _) => records.push(part.to_vec()),
                (FIRST, _) => begun = Some(part.to_vec()),
                (MIDDLE, Some(begun)) => begun.extend_from_slice(part),
                (LAST, Some(last)) => {
                    last.extend_from_slice(part);
                    records.extend(begun.take());
                }
                _ => return records,
            }
        }
    }
    records
}

fn head(rest: &mut Bytes<'_>) -> Option<(u32, usize, u8)> {
    let sum = u32::from_le_bytes(rest.array()?);
    let length = usize::from(u16::from_le_bytes(rest.array()?));
    let [kind] = rest.array()?;
    Some((sum, length, kind))
}

fn read_log(log: &[u8], changes: &mut Changes) -> Result<()> {
    for record in records(log) {
        read_batch(&mut Bytes(&record), changes).ok_or(LevelDbError::Damaged("a log"))?;
    }
    Ok(())
}

/// Changes that were made together.
fn read_batch(batch: &mut Bytes<'_>, changes: &mut Changes) -> Option<()> {
    let first = u64::from_le_bytes(batch.array()?);
    let count = u32::from_le_bytes(batch.array()?);
    for at in 0..u64::from(count) {
        let [kind] = batch.array()?;
        let key = batch.text()?;
        let value = match kind {
            0 => None,
            1 => Some(batch.text()?),
            _ => return None,
        };
        note(changes, first + at, key, value);
    }
    Some(())
}

fn note(changes: &mut Changes, number: u64, key: &[u8], value: Option<&[u8]>) {
    let is_newer = changes.get(key).is_none_or(|(other, _)| *other < number);
    if is_newer {
        changes.insert(key.to_vec(), (number, value.map(<[u8]>::to_vec)));
    }
}

fn read_table(table: &[u8], changes: &mut Changes) -> Result<()> {
    let damaged = LevelDbError::Damaged("a table");
    let read = || {
        let mut footer = Bytes(table.get(table.len().checked_sub(FOOTER)?..)?);
        let magic = u64::from_le_bytes(footer.0.last_chunk().copied()?);
        if magic != MAGIC {
            return None;
        }
        // Where the filters are, which only help to find one key.
        footer.place()?;
        let index = block(table, footer.place()?)?;
        entries(&index)?
            .into_iter()
            .map(|(_, place)| entries(&block(table, Bytes(&place).place()?)?))
            .collect::<Option<Vec<_>>>()
    };
    for (key, value) in read().ok_or(damaged)?.into_iter().flatten() {
        // Behind the key are the number of the change and its kind.
        let Some((key, tail)) = key.split_last_chunk::<8>() else {
            return Err(LevelDbError::Damaged("a table"));
        };
        let tail = u64::from_le_bytes(*tail);
        let is_kept = tail & 0xFF != 0;
        note(changes, tail >> 8, key, is_kept.then_some(&value));
    }
    Ok(())
}

/// A block, unpacked.
fn block(table: &[u8], (at, size): (usize, usize)) -> Option<Vec<u8>> {
    let whole = table.get(at..at.checked_add(size)?.checked_add(BLOCK_TAIL)?)?;
    let (content, tail) = whole.split_at(size);
    let (kind, sum) = tail.split_first()?;
    if checksum(&[content, &[*kind]]) != u32::from_le_bytes(sum.try_into().ok()?) {
        return None;
    }
    match kind {
        0 => Some(content.to_vec()),
        1 => {
            let size = snap::raw::decompress_len(content).ok()?;
            if size as u64 > LARGEST_FILE {
                return None;
            }
            snap::raw::Decoder::new().decompress_vec(content).ok()
        }
        _ => None,
    }
}

type Entry = (Vec<u8>, Vec<u8>);

/// What is in a block. A key only has what is different from the one before it.
fn entries(block: &[u8]) -> Option<Vec<Entry>> {
    let (rest, count) = block.split_last_chunk::<4>()?;
    let starts = usize::try_from(u32::from_le_bytes(*count)).ok()?;
    let end = rest.len().checked_sub(starts.checked_mul(4)?)?;

    let mut rest = Bytes(&rest[..end]);
    let mut entries: Vec<Entry> = Vec::new();
    while !rest.0.is_empty() {
        let (shared, own, size) = (rest.size()?, rest.size()?, rest.size()?);
        let before = entries.last().map(|(key, _)| key.as_slice());
        let mut key = before.unwrap_or_default().get(..shared)?.to_vec();
        key.extend_from_slice(rest.take(own)?);
        entries.push((key, rest.take(size)?.to_vec()));
    }
    Some(entries)
}

/// Bytes that are read from the front.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    /// A number in as few bytes as it needs, seven bits in each.
    fn number(&mut self) -> Option<u64> {
        let mut number = 0;
        for shift in (0..64).step_by(7) {
            let [byte] = self.array()?;
            number |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Some(number);
            }
        }
        None
    }

    fn size(&mut self) -> Option<usize> {
        self.number()?.try_into().ok()
    }

    /// Bytes behind their length.
    fn text(&mut self) -> Option<&'a [u8]> {
        let size = self.size()?;
        self.take(size)
    }

    /// Where a block is.
    fn place(&mut self) -> Option<(usize, usize)> {
        Some((self.size()?, self.size()?))
    }
}

/// CRC-32C, changed as `LevelDB` does so that a sum of data with sums in it stays useful.
fn checksum(parts: &[&[u8]]) -> u32 {
    const POLYNOMIAL: u32 = 0x82F6_3B78;
    let mut sum = !0_u32;
    for byte in parts.iter().copied().flatten() {
        sum ^= u32::from(*byte);
        for _ in 0..8 {
            sum = (sum >> 1) ^ (POLYNOMIAL * (sum & 1));
        }
    }
    (!sum).rotate_right(15).wrapping_add(0xA282_EAD8)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// One change: a key and its new value, or none.
    pub(crate) type Change<'a> = (&'a [u8], Option<&'a [u8]>);

    fn number(mut number: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        while number >= 0x80 {
            bytes.push(u8::try_from(number & 0x7F).unwrap() | 0x80);
            number >>= 7;
        }
        bytes.push(u8::try_from(number).unwrap());
        bytes
    }

    fn text(text: &[u8]) -> Vec<u8> {
        [number(text.len()), text.to_vec()].concat()
    }

    fn log(records: &[Vec<u8>]) -> Vec<u8> {
        let mut log = Vec::new();
        for record in records {
            let mut rest = record.as_slice();
            let mut is_first = true;
            loop {
                let mut room = BLOCK - log.len() % BLOCK;
                if room < RECORD_HEAD {
                    log.resize(log.len() + room, 0);
                    room = BLOCK;
                }
                let (part, after) = rest.split_at(rest.len().min(room - RECORD_HEAD));
                let kind: u8 = match (is_first, after.is_empty()) {
                    (true, true) => 1,
                    (true, false) => 2,
                    (false, false) => 3,
                    (false, true) => 4,
                };
                log.extend(checksum(&[&[kind], part]).to_le_bytes());
                log.extend(u16::try_from(part.len()).unwrap().to_le_bytes());
                log.push(kind);
                log.extend(part);
                (rest, is_first) = (after, false);
                if rest.is_empty() {
                    break;
                }
            }
        }
        log
    }

    fn batch(first: u64, changes: &[Change<'_>]) -> Vec<u8> {
        let mut batch = first.to_le_bytes().to_vec();
        batch.extend(u32::try_from(changes.len()).unwrap().to_le_bytes());
        for (key, value) in changes {
            batch.push(u8::from(value.is_some()));
            batch.extend(text(key));
            batch.extend(value.map(text).into_iter().flatten());
        }
        batch
    }

    /// Writes a database that has all its changes in a log.
    pub(crate) fn write(folder: &Path, changes: &[Change<'_>]) {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join("CURRENT"), "MANIFEST-000001\n").unwrap();
        let edit = [vec![2], number(3)].concat();
        fs::write(folder.join("MANIFEST-000001"), log(&[edit])).unwrap();
        fs::write(folder.join("000003.log"), log(&[batch(1, changes)])).unwrap();
    }

    fn value(folder: &Path, key: &[u8]) -> Option<Vec<u8>> {
        read(folder).unwrap().remove(key)
    }

    #[test]
    fn the_last_change_of_a_key_counts() {
        let folder = tempfile::tempdir().unwrap();
        write(
            folder.path(),
            &[
                (b"a", Some(b"1")),
                (b"b", Some(b"2")),
                (b"a", Some(b"3")),
                (b"b", None),
            ],
        );

        let kept = read(folder.path()).unwrap();

        assert_eq!(kept, BTreeMap::from([(b"a".to_vec(), b"3".to_vec())]));
    }

    #[test]
    fn a_value_that_crosses_blocks_is_whole() {
        let folder = tempfile::tempdir().unwrap();
        let long = b"0123456789".repeat(10_000);
        write(
            folder.path(),
            &[(b"a", Some(&long)), (b"b", Some(b"after"))],
        );

        assert_eq!(value(folder.path(), b"a"), Some(long));
        assert_eq!(value(folder.path(), b"b"), Some(b"after".to_vec()));
    }

    #[test]
    fn a_log_that_was_not_written_to_the_end_counts_as_far_as_it_goes() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), &[(b"a", Some(b"1"))]);
        let path = folder.path().join("000003.log");
        let mut torn = log(&[
            batch(1, &[(b"a", Some(b"1"))]),
            batch(2, &[(b"a", Some(b"2"))]),
        ]);
        torn.truncate(torn.len() - 1);
        fs::write(&path, &torn).unwrap();
        assert_eq!(value(folder.path(), b"a"), Some(b"1".to_vec()));

        // Nor does a record count whose bytes changed.
        let mut changed = log(&[batch(1, &[(b"a", Some(b"1"))])]);
        *changed.last_mut().unwrap() ^= 1;
        fs::write(&path, &changed).unwrap();
        assert_eq!(value(folder.path(), b"a"), None);
    }

    #[test]
    fn an_older_log_does_not_count_any_more() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), &[(b"a", Some(b"1"))]);
        let old = log(&[batch(9, &[(b"a", Some(b"old"))])]);
        fs::write(folder.path().join("000002.log"), old).unwrap();

        assert_eq!(value(folder.path(), b"a"), Some(b"1".to_vec()));
    }

    #[test]
    fn nothing_leads_out_of_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), &[]);
        fs::write(folder.path().join("CURRENT"), "MANIFEST-../../x").unwrap();

        assert!(matches!(
            read(folder.path()),
            Err(LevelDbError::Damaged("CURRENT"))
        ));
    }

    #[test]
    fn a_table_that_is_missing_or_damaged_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), &[]);
        let edit = [vec![7, 0, 5, 9], text(b"a"), text(b"b")].concat();
        fs::write(folder.path().join("MANIFEST-000001"), log(&[edit])).unwrap();
        assert!(matches!(read(folder.path()), Err(LevelDbError::File(_))));

        for damaged in [Vec::new(), vec![0; 100], b"x".repeat(FOOTER)] {
            fs::write(folder.path().join("000005.ldb"), damaged).unwrap();
            assert!(matches!(
                read(folder.path()),
                Err(LevelDbError::Damaged("a table"))
            ));
        }
    }
}
