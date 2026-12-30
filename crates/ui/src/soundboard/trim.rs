//! Cuts a sound: which part of it is kept, and how that is chosen with the mouse.

use veyvox_protocol::soundboard::MIN_SOUND_SECONDS as MIN;

/// What two times may differ by and still be the same one.
const SAME: f64 = 1e-9;
/// Seconds between two times under the picture of a sound.
const STEPS: [f64; 11] = [
    1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0,
];

/// A part of a sound, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Selection {
    pub(super) start: f64,
    pub(super) end: f64,
}

impl Selection {
    pub(super) fn length(self) -> f64 {
        (self.end - self.start).max(0.0)
    }

    /// As much from the beginning as can be kept.
    pub(super) fn whole(limits: Limits) -> Self {
        Self {
            start: 0.0,
            end: limits.total.min(limits.most),
        }
    }

    pub(super) fn is_whole(self, limits: Limits) -> bool {
        let whole = Self::whole(limits);
        self.start <= 0.0 && self.end >= whole.end - SAME && self.length() <= limits.most + SAME
    }
}

/// How long the sound is, and how much of it the space takes. In seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Limits {
    pub(super) total: f64,
    pub(super) most: f64,
}

/// One end of a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edge {
    Start,
    End,
}

/// What a drag does, which depends on where it began.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Grab {
    Edge(Edge),
    /// The selection, picked up so far behind its start.
    Move {
        offset: f64,
    },
    /// Another selection from here.
    New {
        anchor: f64,
    },
}

/// Drags land on what the fields show. The limits are exact, and count afterwards.
fn hundredths(time: f64) -> f64 {
    (time * 100.0).round() / 100.0
}

/// Like `clamp`, but with bounds that can contradict each other: the lower one counts.
fn between(value: f64, low: f64, high: f64) -> f64 {
    value.min(high).max(low)
}

impl Grab {
    /// What was pressed at a time, beside the ends.
    pub(super) fn at(selection: Selection, limits: Limits, time: f64) -> Self {
        let Selection { start, end } = selection;
        let is_everything = start <= 0.0 && end >= limits.total - SAME;
        if !is_everything && (start..=end).contains(&time) {
            return Self::Move {
                offset: time - start,
            };
        }
        Self::New {
            anchor: between(hundredths(time), 0.0, limits.total),
        }
    }

    /// The selection once this was dragged to a time.
    pub(super) fn drag(self, now: Selection, limits: Limits, time: f64) -> Selection {
        let Selection { start, end } = now;
        let Limits { total, most } = limits;
        match self {
            Self::Edge(Edge::Start) => Selection {
                start: between(
                    hundredths(time),
                    (end - most).max(0.0),
                    (end - MIN).max(0.0),
                ),
                end,
            },
            Self::Edge(Edge::End) => Selection {
                start,
                end: between(
                    hundredths(time),
                    total.min(start + MIN),
                    total.min(start + most),
                ),
            },
            Self::Move { offset } => {
                let length = end - start;
                let start = between(hundredths(time - offset), 0.0, (total - length).max(0.0));
                Selection {
                    start,
                    end: total.min(start + length),
                }
            }
            Self::New { anchor } => {
                let to = between(hundredths(time), 0.0, total);
                let next = if to >= anchor {
                    Selection {
                        start: anchor,
                        end: to.min(anchor + most),
                    }
                } else {
                    Selection {
                        start: to.max(anchor - most),
                        end: anchor,
                    }
                };
                if next.length() < MIN { now } else { next }
            }
        }
    }
}

/// Times to write under the picture of a sound, `gap` pixels apart or more. Its end has a
/// text of its own.
pub(super) fn ticks(total: f64, width: f64, gap: f64) -> Vec<f64> {
    let step = STEPS
        .into_iter()
        .find(|seconds| seconds / total * width >= gap)
        .unwrap_or(total);
    let mut ticks = vec![0.0];
    let mut time = step;
    while step > 0.0 && time <= total - step * 0.75 {
        ticks.push(time);
        time += step;
    }
    ticks
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        total: 60.0,
        most: 30.0,
    };

    fn part(start: f64, end: f64) -> Selection {
        Selection { start, end }
    }

    #[test]
    fn at_first_as_much_is_selected_as_the_space_takes() {
        assert_eq!(Selection::whole(LIMITS), part(0.0, 30.0));
        assert!(part(0.0, 30.0).is_whole(LIMITS));
        assert!(!part(0.0, 40.0).is_whole(LIMITS));
        assert!(!part(1.0, 30.0).is_whole(LIMITS));
    }

    #[test]
    fn an_end_goes_no_further_than_the_limits() {
        let start = Grab::Edge(Edge::Start);
        let end = Grab::Edge(Edge::End);
        let now = part(20.0, 40.0);

        assert_eq!(start.drag(now, LIMITS, 2.0), part(10.0, 40.0));
        assert_eq!(start.drag(now, LIMITS, 50.0), part(39.9, 40.0));
        assert_eq!(end.drag(now, LIMITS, 59.0), part(20.0, 50.0));
        assert_eq!(end.drag(now, LIMITS, 0.0), part(20.0, 20.1));
    }

    #[test]
    fn the_middle_moves_the_selection_and_keeps_its_length() {
        let now = part(10.0, 20.0);
        let grab = Grab::at(now, LIMITS, 12.0);

        assert_eq!(grab, Grab::Move { offset: 2.0 });
        assert_eq!(grab.drag(now, LIMITS, 32.0), part(30.0, 40.0));
        assert_eq!(grab.drag(now, LIMITS, -5.0), part(0.0, 10.0));
        assert_eq!(grab.drag(now, LIMITS, 90.0), part(50.0, 60.0));
    }

    #[test]
    fn anywhere_else_begins_another_selection_in_both_directions() {
        let now = part(10.0, 20.0);
        let grab = Grab::at(now, LIMITS, 40.0);

        assert_eq!(grab, Grab::New { anchor: 40.0 });
        assert_eq!(grab.drag(now, LIMITS, 45.0), part(40.0, 45.0));
        assert_eq!(grab.drag(now, LIMITS, 35.0), part(35.0, 40.0));
        assert_eq!(grab.drag(now, LIMITS, 1.0), part(10.0, 40.0));
        // Too short to be meant.
        assert_eq!(grab.drag(now, LIMITS, 40.05), now);
    }

    #[test]
    fn whoever_has_everything_selected_selects_anew_inside_of_it() {
        let limits = Limits {
            total: 5.0,
            most: 30.0,
        };
        assert_eq!(
            Grab::at(part(0.0, 5.0), limits, 2.0),
            Grab::New { anchor: 2.0 }
        );
    }

    #[test]
    fn times_do_not_run_into_each_other_or_the_end() {
        assert_eq!(ticks(5.0, 800.0, 64.0), [0.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(ticks(60.0, 320.0, 64.0), [0.0, 15.0, 30.0, 45.0]);
        assert_eq!(ticks(0.5, 100.0, 300.0), [0.0]);
    }
}
