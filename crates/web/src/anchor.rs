//! Which offset shows of a list what showed before it changed. The same rules as in the
//! engine of the app, see `vendor/blitz-dom/src/scroll_anchor.rs`.

/// Whoever is this close to the end, in pixels, follows it.
const AT_END: f64 = 150.0;

/// A list at some moment. `R` says which row is which.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Layout<R> {
    pub(crate) rows: Vec<Row<R>>,
    /// How far it can be scrolled.
    pub(crate) end: f64,
    pub(crate) height: f64,
    pub(crate) client_height: f64,
}

/// Where a row is in the content of its list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Row<R> {
    pub(crate) id: R,
    pub(crate) top: f64,
    pub(crate) height: f64,
}

/// A request to scroll to a row.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Here<R> {
    /// Another one is another request.
    pub(crate) token: String,
    pub(crate) row: R,
    /// What is left free above it, `None` to put it in the middle.
    free: Option<f64>,
}

impl<R> Here<R> {
    pub(crate) fn read(row: R, value: &str) -> Option<Self> {
        let (token, free) = value.split_once(' ')?;
        let free = if free == "center" {
            None
        } else {
            Some(free.parse().ok()?)
        };
        Some(Self {
            token: token.to_owned(),
            row,
            free,
        })
    }
}

impl<R: PartialEq> Layout<R> {
    /// The offset that shows what `offset` showed in `before`.
    pub(crate) fn hold(&self, before: &Self, offset: f64, follows_end: bool) -> f64 {
        if follows_end && before.end - offset <= AT_END {
            return self.end;
        }
        let mut seen = before
            .rows
            .iter()
            .filter(|row| row.top + row.height > offset);
        let moved = seen.find_map(|old| {
            let row = self.rows.iter().find(|row| row.id == old.id)?;
            Some(row.top - old.top)
        });
        self.within(offset + moved.unwrap_or(0.0))
    }

    /// The offset that shows a row as it was asked. `None` if it is not there yet.
    pub(crate) fn offset_of(&self, here: &Here<R>) -> Option<f64> {
        let row = self.rows.iter().find(|row| row.id == here.row)?;
        let free = here.free.unwrap_or((self.client_height - row.height) / 2.0);
        Some(self.within(row.top - free))
    }

    fn within(&self, offset: f64) -> f64 {
        offset.max(0.0).min(self.end)
    }

    /// Whether whoever fills the list has to hear of it.
    pub(crate) fn is_news_after(&self, before: &Self) -> bool {
        (before.height, before.client_height) != (self.height, self.client_height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: f64 = 300.0;

    /// Rows with these heights below each other.
    fn list(rows: &[(u32, f64)]) -> Layout<u32> {
        let mut top = 0.0;
        let rows = rows
            .iter()
            .map(|&(id, height)| {
                let row = Row { id, top, height };
                top += height;
                row
            })
            .collect();
        Layout {
            rows,
            end: (top - VIEW).max(0.0),
            height: top,
            client_height: VIEW,
        }
    }

    fn ten() -> Vec<(u32, f64)> {
        (0..10).map(|id| (id, 100.0)).collect()
    }

    #[test]
    fn whoever_is_at_the_end_follows_it() {
        let mut rows = ten();
        let before = list(&rows);
        rows.push((10, 100.0));
        assert!((list(&rows).hold(&before, 660.0, true) - 800.0).abs() < 0.1);
        assert!((list(&rows).hold(&before, 660.0, false) - 660.0).abs() < 0.1);
    }

    #[test]
    fn whoever_reads_further_up_keeps_what_they_see() {
        let before = list(&ten());
        let mut rows = ten();
        rows.insert(0, (99, 100.0));
        assert!((list(&rows).hold(&before, 250.0, true) - 350.0).abs() < 0.1);
        rows[1].1 = 250.0;
        assert!((list(&rows).hold(&before, 250.0, true) - 500.0).abs() < 0.1);
    }

    #[test]
    fn the_next_row_holds_when_the_first_one_seen_is_gone() {
        let before = list(&ten());
        let mut rows = ten();
        rows.remove(2);
        assert!((list(&rows).hold(&before, 250.0, true) - 150.0).abs() < 0.1);
    }

    #[test]
    fn a_row_is_shown_as_it_was_asked() {
        let list = list(&ten());
        let offset = |value: &str| list.offset_of(&Here::read(4, value).unwrap()).unwrap();
        assert!((offset("1 64") - 336.0).abs() < 0.1);
        assert!((offset("2 center") - 300.0).abs() < 0.1);
        assert_eq!(list.offset_of(&Here::read(44, "3 0").unwrap()), None);
        assert_eq!(Here::read(4, "4"), None);
    }

    #[test]
    fn a_change_of_height_is_news() {
        let before = list(&ten());
        assert!(!list(&ten()).is_news_after(&before));
        let mut rows = ten();
        rows[0].1 = 120.0;
        assert!(list(&rows).is_news_after(&before));
    }
}
