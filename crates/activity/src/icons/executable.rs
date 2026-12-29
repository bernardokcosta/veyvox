//! The picture inside of a program of Windows.
//!
//! The file can be anything and hundreds of megabytes long, so it is not read as a whole:
//! every place and length in it is compared with how long it is, and every count has an
//! end. What does not add up has no picture.

use std::{
    cmp::Reverse,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use super::bitmap::{long, short, to_png};

const ICON: u32 = 3;
const ICON_GROUP: u32 = 14;
/// Set where a number is the place of more, or a name and no number.
const FLAG: u32 = 1 << 31;

const MOST_SECTIONS: u16 = 96;
const MOST_ENTRIES: u32 = 4096;
const MOST_PICTURES: usize = 64;
const LARGEST_RESOURCE: u32 = 1024 * 1024;

/// The largest picture of a program that is a PNG of at most this many bytes.
pub(super) fn icon(program: &Path, largest: usize) -> Option<Vec<u8>> {
    let about = std::fs::metadata(program)
        .ok()
        .filter(std::fs::Metadata::is_file)?;
    let mut program = Program::open(File::open(program).ok()?, about.len())?;
    let group = program.resource(ICON_GROUP, None)?;

    pictures(&group).into_iter().find_map(|number| {
        let picture = program.resource(ICON, Some(u32::from(number)))?;
        let is_png = picture.starts_with(b"\x89PNG\r\n\x1a\n");
        let picture = if is_png {
            Some(picture)
        } else {
            to_png(&picture)
        };
        picture.filter(|picture| picture.len() <= largest)
    })
}

/// The numbers of the pictures in a group, the largest and most colorful first.
fn pictures(group: &[u8]) -> Vec<u16> {
    const ICONS: u16 = 1;
    if short(group, 2) != Some(ICONS) {
        return Vec::new();
    }

    let count = usize::from(short(group, 4).unwrap_or_default()).min(MOST_PICTURES);
    let (entries, _) = group.get(6..).unwrap_or_default().as_chunks::<14>();
    let entries = entries.iter().take(count);
    let mut pictures: Vec<_> = entries
        .filter_map(|entry| {
            // There is no space for 256.
            let width = entry[0]
                .checked_sub(1)
                .map_or(256, |width| u16::from(width) + 1);
            Some((width, short(entry, 6)?, short(entry, 12)?))
        })
        .collect();
    pictures.sort_by_key(|(width, bits, _)| Reverse((*width, *bits)));

    pictures.into_iter().map(|(_, _, number)| number).collect()
}

/// An open program.
struct Program<R> {
    file: R,
    length: u64,
    sections: Vec<Section>,
    /// Where the resources begin.
    resources: u64,
}

/// A part of the file, which is somewhere else once the program runs.
struct Section {
    place: u32,
    length: u32,
    in_file: u32,
}

impl<R: Read + Seek> Program<R> {
    fn open(mut file: R, length: u64) -> Option<Self> {
        let start = read(&mut file, length, 0, 64)?;
        if !start.starts_with(b"MZ") {
            return None;
        }

        let header = u64::from(long(&start, 0x3C)?);
        let about = read(&mut file, length, header, 24)?;
        let count = short(&about, 6).filter(|count| *count <= MOST_SECTIONS)?;
        if !about.starts_with(b"PE\0\0") {
            return None;
        }

        let options_length = short(&about, 20)?;
        let options = read(&mut file, length, header + 24, options_length.into())?;
        // Programs for 32 and 64 bits.
        let resources = match short(&options, 0)? {
            0x10B => long(&options, 96 + 16)?,
            0x20B => long(&options, 112 + 16)?,
            _ => return None,
        };

        let sections = header + 24 + u64::from(options_length);
        let sections = read(&mut file, length, sections, u32::from(count) * 40)?;
        let (sections, _) = sections.as_chunks::<40>();
        let sections = sections.iter().filter_map(|section| {
            Some(Section {
                place: long(section, 12)?,
                length: long(section, 8)?.max(long(section, 16)?),
                in_file: long(section, 20)?,
            })
        });
        let sections: Vec<_> = sections.collect();

        Some(Self {
            file,
            length,
            resources: in_file(&sections, resources).filter(|_| resources != 0)?,
            sections,
        })
    }

    /// A resource of a kind: the one with a number, or else the first.
    ///
    /// They are kept by kind, then by number, then by language, of which the first will do.
    fn resource(&mut self, kind: u32, number: Option<u32>) -> Option<Vec<u8>> {
        let numbers = self.entry(0, Some(kind))?;
        let languages = self.entry(numbers & !FLAG, number)?;
        let place = if languages & FLAG == 0 {
            languages
        } else {
            self.entry(languages & !FLAG, None)?
        };
        if numbers & FLAG == 0 || place & FLAG != 0 {
            return None;
        }

        let about = self.read(self.resources + u64::from(place), 8)?;
        let size = long(&about, 4).filter(|size| (1..=LARGEST_RESOURCE).contains(size))?;
        let place = in_file(&self.sections, long(&about, 0)?)?;
        self.read(place, size)
    }

    /// Where an entry of a table leads.
    fn entry(&mut self, table: u32, number: Option<u32>) -> Option<u32> {
        let table = self.resources + u64::from(table);
        let header = self.read(table, 16)?;
        let count = u32::from(short(&header, 12)?) + u32::from(short(&header, 14)?);
        if count > MOST_ENTRIES {
            return None;
        }

        let entries = self.read(table + 16, count * 8)?;
        let (entries, _) = entries.as_chunks::<8>();
        let mut entries = entries.iter();
        let entry = entries.find(|entry| number.is_none() || long(*entry, 0) == number)?;
        long(entry, 4)
    }

    fn read(&mut self, place: u64, length: u32) -> Option<Vec<u8>> {
        read(&mut self.file, self.length, place, length)
    }
}

/// Reads a part of the file. Nothing if the file ends before it does.
fn read(file: &mut (impl Read + Seek), end: u64, place: u64, length: u32) -> Option<Vec<u8>> {
    if place.checked_add(length.into())? > end {
        return None;
    }

    let mut bytes = vec![0; usize::try_from(length).ok()?];
    file.seek(SeekFrom::Start(place)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn in_file(sections: &[Section], place: u32) -> Option<u64> {
    sections.iter().find_map(|section| {
        let inside = place.checked_sub(section.place)?;
        (inside < section.length).then(|| u64::from(section.in_file) + u64::from(inside))
    })
}

/// Programs for tests, with nothing but pictures in them.
#[cfg(test)]
pub(super) mod testing {
    use super::{FLAG, ICON, ICON_GROUP};

    const PLACE: u32 = 0x1000;
    const IN_FILE: u32 = 0x200;

    /// A table with entries: a number and where it leads.
    fn table(entries: &[(u32, u32)]) -> Vec<u8> {
        let mut bytes = vec![0; 14];
        bytes.extend(u16::try_from(entries.len()).expect("few").to_le_bytes());
        for (number, target) in entries {
            bytes.extend(number.to_le_bytes());
            bytes.extend(target.to_le_bytes());
        }
        bytes
    }

    fn group(pictures: &[(u16, u16, u16)]) -> Vec<u8> {
        let mut bytes = vec![0, 0, 1, 0];
        bytes.extend(u16::try_from(pictures.len()).expect("few").to_le_bytes());
        for (width, bits, number) in pictures {
            let width = u8::try_from(*width).unwrap_or_default();
            bytes.extend([width, width, 0, 0, 1, 0]);
            bytes.extend(bits.to_le_bytes());
            bytes.extend([0; 4]);
            bytes.extend(number.to_le_bytes());
        }
        bytes
    }

    /// A number and what it is of.
    type Resource = (u32, Vec<u8>);

    /// The resources: tables first, then places and lengths, then the pictures.
    fn resources(pictures: &[(u32, &[u8])], group_of: Option<&[(u16, u16, u16)]>) -> Vec<u8> {
        let mut kinds: Vec<(u32, Vec<Resource>)> = Vec::new();
        let icons = pictures
            .iter()
            .map(|(number, bytes)| (*number, bytes.to_vec()));
        kinds.push((ICON, icons.collect()));
        kinds.extend(group_of.map(|pictures| (ICON_GROUP, vec![(1, group(pictures))])));

        let length = |entries: usize| u32::try_from(16 + entries * 8).expect("small");
        let count: usize = kinds.iter().map(|(_, resources)| resources.len()).sum();
        let mut next = length(kinds.len());
        let mut first = Vec::new();
        let mut numbers = Vec::new();
        for (kind, resources) in &kinds {
            first.push((*kind, FLAG | next));
            next += length(resources.len());
        }
        let abouts = next + u32::try_from(count).expect("few") * length(1);
        let mut languages = Vec::new();
        for (_, resources) in &kinds {
            let entries = resources.iter().map(|(number, _)| {
                let at = u32::try_from(languages.len()).expect("few");
                languages.push(table(&[(0x409, abouts + at * 16)]));
                (*number, FLAG | (next + at * length(1)))
            });
            numbers.push(table(&entries.collect::<Vec<_>>()));
        }

        let mut place = abouts + u32::try_from(count).expect("few") * 16;
        let mut about = Vec::new();
        let mut content = Vec::new();
        for (_, bytes) in kinds.iter().flat_map(|(_, resources)| resources) {
            let size = u32::try_from(bytes.len()).expect("small");
            for number in [PLACE + place, size, 0, 0] {
                about.extend(number.to_le_bytes());
            }
            content.extend(bytes);
            place += size;
        }

        [
            table(&first),
            numbers.concat(),
            languages.concat(),
            about,
            content,
        ]
        .concat()
    }

    /// A program with pictures by number, and a group that lists width, bits and number.
    pub(in crate::icons) fn program(
        pictures: &[(u32, &[u8])],
        group: Option<&[(u16, u16, u16)]>,
    ) -> Vec<u8> {
        let resources = resources(pictures, group);
        let size = u32::try_from(resources.len()).expect("small");
        let mut bytes = vec![0; IN_FILE as usize];
        let mut write = |at: usize, value: u32, length: usize| {
            bytes[at..at + length].copy_from_slice(&value.to_le_bytes()[..length]);
        };
        write(0, 0x5A4D, 2);
        write(0x3C, 0x40, 4);
        write(0x40, 0x4550, 4);
        write(0x46, 1, 2);
        write(0x54, 240, 2);
        let options = 0x58;
        write(options, 0x20B, 2);
        write(options + 112 + 16, PLACE, 4);
        write(options + 112 + 20, size, 4);
        let section = options + 240;
        write(section + 8, size, 4);
        write(section + 12, PLACE, 4);
        write(section + 16, size, 4);
        write(section + 20, IN_FILE, 4);
        bytes.extend(resources);

        bytes
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{testing::program, *};
    use crate::icons::bitmap::tests::bitmap;

    const LARGE: &[u8] = b"\x89PNG\r\n\x1a\na large picture";
    const SMALL: &[u8] = b"\x89PNG\r\n\x1a\nsmall";

    fn icon_of(bytes: &[u8], largest: usize) -> Option<Vec<u8>> {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("game.exe");
        std::fs::write(&file, bytes).expect("written");

        icon(&file, largest)
    }

    #[rstest]
    #[case::largest(1000, Some(LARGE))]
    #[case::largest_that_fits(SMALL.len(), Some(SMALL))]
    #[case::none_fits(5, None)]
    fn the_largest_picture_is_taken(#[case] largest: usize, #[case] expected: Option<&[u8]>) {
        let bytes = program(
            &[(1, SMALL), (2, LARGE)],
            Some(&[(16, 32, 1), (256, 32, 2)]),
        );

        assert_eq!(icon_of(&bytes, largest).as_deref(), expected);
    }

    #[test]
    fn of_two_with_a_size_the_more_colorful_is_taken() {
        let bytes = program(&[(1, SMALL), (2, LARGE)], Some(&[(32, 4, 1), (32, 32, 2)]));

        assert_eq!(icon_of(&bytes, 1000).as_deref(), Some(LARGE));
    }

    #[test]
    fn older_pictures_become_png() {
        let picture = bitmap(24, &[], &[0; 16], &[0; 8]);
        let bytes = program(&[(7, &picture)], Some(&[(2, 24, 7)]));

        assert!(icon_of(&bytes, 1000).is_some_and(|icon| icon.starts_with(b"\x89PNG")));
    }

    #[rstest]
    #[case::no_picture(program(&[], None))]
    #[case::picture_missing(program(&[(1, SMALL)], Some(&[(16, 32, 9)])))]
    #[case::text(b"MZ but nothing else".to_vec())]
    #[case::empty(Vec::new())]
    #[case::cut_off({
        let bytes = program(&[(1, SMALL)], Some(&[(16, 32, 1)]));
        bytes[..bytes.len() - 30].to_vec()
    })]
    fn what_has_no_picture_has_none(#[case] bytes: Vec<u8>) {
        assert_eq!(icon_of(&bytes, 1000), None);
    }

    #[test]
    fn a_folder_is_no_program() {
        let folder = tempfile::tempdir().expect("a folder");

        assert_eq!(icon(folder.path(), 1000), None);
        assert_eq!(icon(&folder.path().join("missing.exe"), 1000), None);
    }

    #[test]
    fn damaged_programs_do_no_harm() {
        let whole = program(&[(1, SMALL)], Some(&[(16, 32, 1)]));
        for seed in 0..2000_usize {
            let mut bytes = whole.clone();
            for step in 0..6 {
                let at = (seed * 31 + step * 97) % bytes.len();
                bytes[at] ^= u8::MAX - u8::try_from((seed + step) % 200).expect("small");
            }

            // Whatever it finds, it ends.
            let _ = Program::open(std::io::Cursor::new(&bytes), bytes.len() as u64).map(
                |mut program| {
                    (
                        program.resource(ICON_GROUP, None),
                        program.resource(ICON, Some(1)),
                    )
                },
            );
        }
    }
}
