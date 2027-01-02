//! Unpacks the package of a game, a `.tar.gz` that somebody else made.
//!
//! Only files and directories with harmless names pass: a link, or a name that leads out
//! of the package, could put a file anywhere. It goes from one file to others, and never
//! is as a whole in memory.

use std::{
    borrow::Cow,
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use flate2::read::MultiGzDecoder;

use super::manifest::{MAX_BUNDLE, parts_of};

const BLOCK: usize = 512;
const MAX_ENTRIES: usize = 10_000;
/// The longest thing that is said about a file.
const MAX_NOTE: u64 = 1024 * 1024;
/// Room for what stands around the files in an archive.
const OVERHEAD: u64 = 16 * 1024 * 1024;

/// Fields of the block in front of each file: where they start, and how long they are.
mod field {
    pub const NAME: (usize, usize) = (0, 100);
    pub const SIZE: (usize, usize) = (124, 12);
    pub const CHECKSUM: (usize, usize) = (148, 8);
    pub const KIND: usize = 156;
    pub const MAGIC: (usize, usize) = (257, 5);
    pub const PREFIX: (usize, usize) = (345, 155);
}

/// Why a package cannot be used. The text is for admins.
#[derive(Debug, thiserror::Error)]
pub(super) enum BadArchive {
    #[error("the package is damaged: {0}")]
    Damaged(&'static str),
    #[error("the package has something in it that is not allowed: {0}")]
    NotAllowed(String),
    #[error("the package is larger than {} MB", MAX_BUNDLE >> 20)]
    TooLarge,
    #[error("the package cannot be unpacked: {0}")]
    Broken(#[from] io::Error),
}

const BREAKS_OFF: BadArchive = BadArchive::Damaged("it breaks off");

type Unpacked<T> = Result<T, BadArchive>;

/// Unpacks `packed` into `directory`, which is replaced at once or not at all.
pub(super) fn unpack(packed: impl Read, directory: &Path) -> Unpacked<()> {
    let name = directory
        .file_name()
        .ok_or(BadArchive::Damaged("it has nowhere to go"))?;
    let mut unfinished = name.to_owned();
    unfinished.push(".unfinished");
    let unfinished = directory.with_file_name(unfinished);
    remove(&unfinished)?;

    let result = (|| {
        fs::create_dir_all(&unfinished)?;
        // A small file can become an endless one, so there is an end to it.
        let archive = MultiGzDecoder::new(packed).take(MAX_BUNDLE * 2 + OVERHEAD);
        read_entries(archive, MAX_BUNDLE, |path, content| {
            write(&unfinished.join(path), content)
        })?;
        remove(directory)?;
        fs::rename(&unfinished, directory)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = remove(&unfinished);
    }
    result
}

/// Removes a directory with all that is in it. It need not exist.
pub(super) fn remove(directory: &Path) -> io::Result<()> {
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Writes a file, or makes a directory if there is no content.
fn write(path: &Path, content: Option<&mut dyn Read>) -> io::Result<()> {
    let Some(content) = content else {
        return fs::create_dir_all(path);
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    io::copy(content, &mut File::create(path)?)?;
    Ok(())
}

/// What is said about the next file before its own block.
#[derive(Debug, Default)]
struct Notes {
    /// About all files that follow.
    lasting: HashMap<String, String>,
    next: HashMap<String, String>,
    long_name: Option<String>,
}

impl Notes {
    fn get(&self, name: &str) -> Option<&str> {
        self.next
            .get(name)
            .or_else(|| self.lasting.get(name))
            .map(String::as_str)
    }
}

/// Hands files and directories to `each`, one after the other. A directory has no content.
fn read_entries(
    mut archive: impl Read,
    most: u64,
    mut each: impl FnMut(&Path, Option<&mut dyn Read>) -> io::Result<()>,
) -> Unpacked<()> {
    let mut count = 0;
    let mut notes = Notes::default();
    let mut size_of_all = 0;
    let mut is_empty = true;
    while let Some(header) = read_header(&mut archive)? {
        is_empty = false;
        if header.iter().all(|byte| *byte == 0) {
            break;
        }
        check_sum(&header)?;

        let kind = header[field::KIND];
        let is_note = matches!(kind, b'x' | b'g' | b'L');
        let size = match notes.get("size").filter(|_| !is_note) {
            Some(size) => size
                .parse()
                .map_err(|_| BadArchive::Damaged("a size is no number"))?,
            None => number(&header, field::SIZE)?,
        };
        let mut content = Content {
            archive: &mut archive,
            left: size,
        };

        match kind {
            b'x' => notes.next = records(&content.note()?)?,
            b'g' => notes.lasting.extend(records(&content.note()?)?),
            b'L' => notes.long_name = Some(until_zero(&content.note()?).into_owned()),
            0 | b'0' | b'5' => {
                if count == MAX_ENTRIES {
                    return Err(BadArchive::NotAllowed(format!(
                        "more than {MAX_ENTRIES} files"
                    )));
                }
                count += 1;
                let is_directory = kind == b'5';
                let name = notes
                    .get("path")
                    .map(str::to_owned)
                    .or_else(|| notes.long_name.clone())
                    .unwrap_or_else(|| name_of(&header));
                notes.next.clear();
                notes.long_name = None;

                if !is_directory {
                    size_of_all += size;
                    if size_of_all > most {
                        return Err(BadArchive::TooLarge);
                    }
                }
                if let Some(path) = safe_path(&name, is_directory)? {
                    each(
                        &path,
                        (!is_directory).then_some(&mut content as &mut dyn Read),
                    )
                    .map_err(why)?;
                }
            }
            b'1' | b'2' => return Err(BadArchive::NotAllowed("a link".to_owned())),
            _ => return Err(BadArchive::NotAllowed("a special file".to_owned())),
        }

        io::copy(&mut content, &mut io::sink()).map_err(why)?;
        let padding = size.next_multiple_of(BLOCK as u64) - size;
        let mut content = Content {
            archive: &mut archive,
            left: padding,
        };
        io::copy(&mut content, &mut io::sink()).map_err(why)?;
    }
    if is_empty {
        return Err(BREAKS_OFF);
    }
    Ok(())
}

/// The block in front of the next file. `None` at the end.
fn read_header(archive: &mut impl Read) -> Unpacked<Option<[u8; BLOCK]>> {
    let mut header = [0; BLOCK];
    let mut length = 0;
    while length < BLOCK {
        match archive.read(&mut header[length..]) {
            Ok(0) if length == 0 => return Ok(None),
            Ok(0) => return Err(BREAKS_OFF),
            Ok(more) => length += more,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(why(error)),
        }
    }
    Ok(Some(header))
}

/// What is wrong if a package cannot be read to its end.
fn why(error: io::Error) -> BadArchive {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        BREAKS_OFF
    } else {
        BadArchive::Broken(error)
    }
}

/// A part of an archive. It is an error if that is not all there.
struct Content<'a, R> {
    archive: &'a mut R,
    left: u64,
}

impl<R: Read> Content<'_, R> {
    /// All of it, for what is said about a file.
    fn note(&mut self) -> Unpacked<Vec<u8>> {
        if self.left > MAX_NOTE {
            return Err(BadArchive::Damaged("notes about a file"));
        }
        let mut note = Vec::new();
        self.read_to_end(&mut note).map_err(why)?;
        Ok(note)
    }
}

impl<R: Read> Read for Content<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let most = usize::try_from(self.left).map_or(buffer.len(), |left| left.min(buffer.len()));
        if most == 0 {
            return Ok(0);
        }
        let length = self.archive.read(&mut buffer[..most])?;
        if length == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= length as u64;
        Ok(length)
    }
}

fn part(header: &[u8], (start, length): (usize, usize)) -> &[u8] {
    &header[start..start + length]
}

fn until_zero(bytes: &[u8]) -> Cow<'_, str> {
    let end = bytes.iter().position(|byte| *byte == 0);
    String::from_utf8_lossy(&bytes[..end.unwrap_or(bytes.len())])
}

fn name_of(header: &[u8]) -> String {
    let name = until_zero(part(header, field::NAME));
    let prefix = until_zero(part(header, field::PREFIX));
    if part(header, field::MAGIC) == b"ustar" && !prefix.is_empty() {
        format!("{prefix}/{name}")
    } else {
        name.into_owned()
    }
}

fn check_sum(header: &[u8]) -> Unpacked<()> {
    let (start, length) = field::CHECKSUM;
    let sum: u64 = header
        .iter()
        .enumerate()
        .map(|(at, byte)| {
            let is_sum = (start..start + length).contains(&at);
            u64::from(if is_sum { b' ' } else { *byte })
        })
        .sum();
    if number(header, field::CHECKSUM)? == sum {
        Ok(())
    } else {
        Err(BadArchive::Damaged("a checksum is wrong"))
    }
}

/// Numbers are octal digits, or bytes if the first bit is set.
fn number(header: &[u8], field: (usize, usize)) -> Unpacked<u64> {
    const BYTES: u8 = 0x80;
    const NEGATIVE: u8 = 0x40;
    const WRONG: BadArchive = BadArchive::Damaged("a number is none");

    let bytes = part(header, field);
    if bytes[0] & BYTES != 0 {
        if bytes[0] & NEGATIVE != 0 {
            return Err(WRONG);
        }
        return bytes[1..]
            .iter()
            .try_fold(u64::from(bytes[0] & !BYTES), |number, byte| {
                Some(number.checked_mul(256)? + u64::from(*byte))
            })
            .ok_or(WRONG);
    }

    let digits = until_zero(bytes);
    let digits = digits.trim();
    if digits.is_empty() {
        return Ok(0);
    }
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(WRONG);
    }
    u64::from_str_radix(digits, 8).map_err(|_| WRONG)
}

/// Lines such as `22 path=web/index.html`, each with its length in front.
fn records(mut bytes: &[u8]) -> Unpacked<HashMap<String, String>> {
    let mut found = HashMap::new();
    while !bytes.is_empty() {
        let read = || {
            let space = bytes.iter().position(|byte| *byte == b' ')?;
            let length: usize = str::from_utf8(&bytes[..space]).ok()?.parse().ok()?;
            let (line, rest) = bytes.split_at_checked(length)?;
            let line = line.get(space + 1..)?.strip_suffix(b"\n")?;
            Some((String::from_utf8_lossy(line), rest))
        };
        let (line, rest) = read().ok_or(BadArchive::Damaged("notes about a file"))?;
        if let Some((name, value)) = line.split_once('=') {
            found.insert(name.to_owned(), value.to_owned());
        }
        bytes = rest;
    }
    Ok(found)
}

/// A path within the package. `None` for the directory of the package itself.
fn safe_path(name: &str, is_directory: bool) -> Unpacked<Option<PathBuf>> {
    let mut path = name;
    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }
    if is_directory {
        path = path.strip_suffix('/').unwrap_or(path);
        if path.is_empty() || path == "." {
            return Ok(None);
        }
    }

    parts_of(path)
        .map(|parts| Some(parts.iter().collect()))
        .ok_or_else(|| {
            let shown: String = name.chars().take(100).collect();
            BadArchive::NotAllowed(format!("the name {shown:?}"))
        })
}

#[cfg(test)]
pub(super) mod tests {
    use std::io::Write as _;

    use flate2::{Compression, write::GzEncoder};
    use rstest::rstest;
    use tempfile::TempDir;

    use super::*;

    fn entry(kind: u8, name: &str, content: &[u8]) -> Vec<u8> {
        let mut header = [0; BLOCK];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[124..135].copy_from_slice(format!("{:011o}", content.len()).as_bytes());
        header[field::KIND] = kind;
        header[257..263].copy_from_slice(b"ustar\0");
        seal(&mut header);

        let mut bytes = header.to_vec();
        bytes.extend(content);
        bytes.resize(bytes.len().next_multiple_of(BLOCK), 0);
        bytes
    }

    fn seal(header: &mut [u8; BLOCK]) {
        header[148..156].fill(b' ');
        let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
        header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    }

    fn pack(entries: &[Vec<u8>]) -> Vec<u8> {
        let mut archive = entries.concat();
        archive.resize(archive.len() + 2 * BLOCK, 0);
        gzip(&archive)
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn note(name: &str, value: &str) -> Vec<u8> {
        let rest = format!(" {name}={value}\n");
        let length = (1..1000).find(|length| length.to_string().len() + rest.len() == *length);
        format!("{}{rest}", length.unwrap()).into_bytes()
    }

    /// What is in the directory where the package goes, if it can be unpacked.
    fn unpacked(packed: &[u8]) -> (TempDir, Unpacked<PathBuf>) {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("dice/1.0.0");
        let result = unpack(packed, &target).map(|()| target);
        (directory, result)
    }

    #[test]
    fn files_and_directories_come_out_as_they_went_in() {
        let long = format!("web/{}/{}.js", "a".repeat(90), "b".repeat(90));
        let packed = pack(&[
            entry(b'5', "./", b""),
            entry(b'0', "./server.mjs", b"export {}"),
            entry(b'5', "web/", b""),
            entry(0, "web/index.html", &[b'x'; 1000]),
            entry(b'x', "notes", &note("path", &long)),
            entry(b'0', "short", b"long"),
            entry(b'L', "notes", b"web/named.js\0"),
            entry(b'0', "short", b"gnu"),
            entry(b'0', "empty", b""),
        ]);

        let (_directory, target) = unpacked(&packed);

        let read = |name: &str| fs::read(target.as_ref().unwrap().join(name)).unwrap();
        assert_eq!(read("server.mjs"), b"export {}");
        assert_eq!(read("web/index.html"), [b'x'; 1000]);
        assert_eq!(read(&long), b"long");
        assert_eq!(read("web/named.js"), b"gnu");
        assert_eq!(read("empty"), b"");
    }

    #[test]
    fn a_name_can_be_in_two_parts() {
        let mut long = entry(b'0', "index.html", b"");
        let mut header = *long.first_chunk::<BLOCK>().unwrap();
        header[345..348].copy_from_slice(b"web");
        seal(&mut header);
        long[..BLOCK].copy_from_slice(&header);

        let (_directory, target) = unpacked(&pack(&[long]));

        assert!(target.unwrap().join("web/index.html").exists());
    }

    #[test]
    fn a_new_package_replaces_the_old_one_whole() {
        let (_directory, target) = unpacked(&pack(&[entry(b'0', "old", b"")]));
        let target = target.unwrap();

        unpack(&*pack(&[entry(b'0', "new", b"")]), &target).unwrap();
        assert!(target.join("new").exists() && !target.join("old").exists());

        assert!(unpack(&*pack(&[entry(b'2', "link", b"")]), &target).is_err());
        assert!(target.join("new").exists());
        assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 1);
    }

    #[rstest]
    #[case::out_of_it(b'0', "../evil")]
    #[case::out_of_it_later(b'0', "web/../../evil")]
    #[case::absolute(b'0', "/etc/passwd")]
    #[case::a_drive(b'0', "C:/evil")]
    #[case::a_stream(b'0', "web/file:stream")]
    #[case::other_slashes(b'0', "..\\evil")]
    #[case::the_directory_itself(b'0', "./")]
    #[case::a_directory_out_of_it(b'5', "../")]
    #[case::a_hard_link(b'1', "link")]
    #[case::a_link(b'2', "link")]
    #[case::a_device(b'3', "device")]
    fn what_could_do_harm_is_refused(#[case] kind: u8, #[case] name: &str) {
        let good = entry(b'0', "good", b"");
        let (directory, target) = unpacked(&pack(&[good, entry(kind, name, b"")]));

        assert!(
            matches!(target, Err(BadArchive::NotAllowed(_))),
            "{target:?}"
        );
        let left = fs::read_dir(directory.path().join("dice")).unwrap();
        assert_eq!(left.count(), 0);
    }

    #[test]
    fn a_damaged_package_is_refused() {
        let whole = entry(b'0', "file", &[1; 600]);
        let mut wrong_sum = whole.clone();
        wrong_sum[0] ^= 1;
        let mut endless = entry(b'x', "notes", &note("size", "99999"));
        endless.extend(&whole);

        for archive in [
            gzip(&whole[..BLOCK]),
            gzip(&whole[..BLOCK + 10]),
            gzip(&wrong_sum),
            gzip(&endless),
            gzip(&entry(b'x', "notes", b"99 path=a\n")),
            gzip(b""),
        ] {
            let (_directory, target) = unpacked(&archive);
            assert!(matches!(target, Err(BadArchive::Damaged(_))), "{target:?}");
        }
        let (_directory, target) = unpacked(b"this is no gzip at all");
        assert!(matches!(target, Err(BadArchive::Broken(_))));
    }

    #[test]
    fn a_package_does_not_grow_without_end() {
        let archive = [entry(b'0', "a", &[1; 60]), entry(b'0', "b", &[1; 60])].concat();
        let count = |most| {
            let mut count = 0;
            read_entries(&*archive, most, |_, _| {
                count += 1;
                Ok(())
            })
            .map(|()| count)
        };

        assert!(matches!(count(119), Err(BadArchive::TooLarge)));
        assert_eq!(count(120).unwrap(), 2);
    }

    #[test]
    fn a_package_has_a_limited_number_of_files() {
        let archive = entry(b'0', "a", b"").repeat(MAX_ENTRIES + 1);
        assert!(matches!(
            read_entries(&*archive, MAX_BUNDLE, |_, _| Ok(())),
            Err(BadArchive::NotAllowed(_))
        ));
    }
}
