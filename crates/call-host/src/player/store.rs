//! What of a file has arrived. Pure rules: what is there, what is missing next, and what is
//! forgotten when there is too much.

use std::collections::BTreeMap;

/// Files are kept in pieces of this size.
const PIECE: u64 = 512 * 1024;
/// How much of one file is kept.
pub(super) const MOST: u64 = 48 * 1024 * 1024;

#[derive(Debug, Default)]
pub(super) struct Store {
    /// Each from its beginning on, and not always to its end.
    pieces: BTreeMap<u64, Vec<u8>>,
    kept: u64,
}

const fn place_in_piece(place: u64) -> usize {
    (place % PIECE) as usize
}

impl Store {
    /// Reads what is there. Nothing at all means that it is missing.
    pub(super) fn read(&self, place: u64, buffer: &mut [u8]) -> usize {
        let piece = self.pieces.get(&(place / PIECE));
        let there = piece.and_then(|piece| piece.get(place_in_piece(place)..));
        let there = there.unwrap_or_default();
        let count = there.len().min(buffer.len());
        buffer[..count].copy_from_slice(&there[..count]);
        count
    }

    /// Up to where everything is there, seen from a place. If it is not there itself, this
    /// is where its piece begins, or goes on.
    pub(super) fn missing_from(&self, place: u64) -> u64 {
        let mut number = place / PIECE;
        loop {
            let there = self.pieces.get(&number).map_or(0, |it| it.len() as u64);
            if there < PIECE {
                return number * PIECE + there;
            }
            number += 1;
        }
    }

    /// Keeps what arrived. What does not go on where a piece ended is of no use.
    pub(super) fn write(&mut self, mut place: u64, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let start = place_in_piece(place);
            let count = bytes.len().min(place_in_piece(PIECE - 1) + 1 - start);
            let (now, later) = bytes.split_at(count);
            let piece = self.pieces.entry(place / PIECE).or_default();
            if let Some(new) = piece
                .len()
                .checked_sub(start)
                .and_then(|known| now.get(known..))
            {
                piece.extend_from_slice(new);
                self.kept += new.len() as u64;
            }
            place += count as u64;
            bytes = later;
        }
    }

    /// Forgets what is farthest from where it is read, if there is too much.
    pub(super) fn tidy(&mut self, reader: u64) {
        while self.kept > MOST {
            let here = reader / PIECE;
            let ends = [self.pieces.first_key_value(), self.pieces.last_key_value()];
            let farthest = ends
                .into_iter()
                .flatten()
                .map(|(number, _)| *number)
                .max_by_key(|number| number.abs_diff(here));
            let Some(piece) = farthest.and_then(|number| self.pieces.remove(&number)) else {
                return;
            };
            self.kept -= piece.len() as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(count: u64, value: u8) -> Vec<u8> {
        vec![value; usize::try_from(count).unwrap()]
    }

    #[test]
    fn what_arrived_is_read_across_pieces() {
        let mut store = Store::default();
        store.write(0, &bytes(PIECE, 1));
        store.write(PIECE, &[2; 10]);

        let mut buffer = [0; 8];
        assert_eq!(store.read(PIECE - 3, &mut buffer), 3);
        assert_eq!(store.read(PIECE + 4, &mut buffer), 6);
        assert_eq!(buffer[..6], [2; 6]);
        assert_eq!(store.read(PIECE + 10, &mut buffer), 0);
        assert_eq!(store.missing_from(5), PIECE + 10);
    }

    #[test]
    fn a_place_that_is_not_there_is_asked_for_from_where_its_piece_begins() {
        let mut store = Store::default();
        assert_eq!(store.missing_from(3 * PIECE + 77), 3 * PIECE);

        store.write(3 * PIECE, &[1; 50]);
        assert_eq!(store.missing_from(3 * PIECE + 77), 3 * PIECE + 50);
    }

    #[test]
    fn what_arrives_twice_is_kept_once_and_what_has_a_gap_before_it_not_at_all() {
        let mut store = Store::default();
        store.write(0, &[1; 10]);
        store.write(5, &[2; 10]);
        store.write(20, &[3; 10]);

        let mut buffer = [0; 40];
        assert_eq!(store.read(0, &mut buffer), 15);
        assert_eq!(buffer[9..12], [1, 2, 2]);
    }

    #[test]
    fn what_is_far_away_is_forgotten_first() {
        let mut store = Store::default();
        for piece in 0..MOST / PIECE + 4 {
            store.write(piece * PIECE, &bytes(PIECE, 1));
        }
        store.tidy(3 * PIECE);

        assert!(store.kept <= MOST);
        let mut buffer = [0; 1];
        assert_eq!(store.read(0, &mut buffer), 1);
        assert_eq!(store.read(3 * PIECE, &mut buffer), 1);
        assert_eq!(store.read(MOST + 2 * PIECE, &mut buffer), 0);
    }
}
