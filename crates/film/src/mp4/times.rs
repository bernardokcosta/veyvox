//! When the pieces of a track are seen or heard, out of the two tables that say it.

use mp4_atom::Stbl;

/// Goes through both tables.
pub(super) struct Times<'a> {
    /// How long pieces last, for so many of them.
    lengths: Repeated<'a, u32>,
    /// How much later than it is decoded a piece is seen.
    later: Option<Repeated<'a, i64>>,
    decoded: i64,
}

impl<'a> Times<'a> {
    pub(super) fn new(table: &'a Stbl) -> Self {
        let lengths = table.stts.entries.iter();
        let later = table.ctts.as_ref().map(|it| it.entries.iter());
        Self {
            lengths: Repeated::new(lengths.map(|it| (it.sample_count, it.sample_delta))),
            later: later.map(|it| Repeated::new(it.map(|it| (it.sample_count, it.sample_offset)))),
            decoded: 0,
        }
    }
}

impl Iterator for Times<'_> {
    type Item = i64;

    fn next(&mut self) -> Option<i64> {
        let length = self.lengths.next()?;
        let later = self.later.as_mut().map_or(Some(0), Iterator::next)?;
        let at = self.decoded.checked_add(later)?;
        self.decoded = self.decoded.checked_add(length.into())?;
        Some(at)
    }
}

/// Values that are written once with how often they come.
struct Repeated<'a, T> {
    runs: Box<dyn Iterator<Item = (u32, T)> + 'a>,
    now: Option<(u32, T)>,
}

impl<'a, T> Repeated<'a, T> {
    fn new(runs: impl Iterator<Item = (u32, T)> + 'a) -> Self {
        Self {
            runs: Box::new(runs),
            now: None,
        }
    }
}

impl<T: Copy> Iterator for Repeated<'_, T> {
    type Item = T;

    fn next(&mut self) -> Option<T> {
        while self.now.is_none_or(|(count, _)| count == 0) {
            self.now = Some(self.runs.next()?);
        }
        let (count, value) = self.now.as_mut()?;
        *count -= 1;
        Some(*value)
    }
}
