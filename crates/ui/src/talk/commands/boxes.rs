//! The text behind the field, with a box around every value of a command.
//!
//! A value is drawn as one box in two tones: its name on the lighter part, what is written on
//! the darker one, with a line around it. The line is dashed while nothing is written. The
//! text has to stay where the field has it, so no box can take room: their ends reach into the
//! spaces around them, which the field writes wide enough for it.

use dioxus::prelude::*;
use veyvox_client::commands::Frame;

use super::Commands;
use crate::talk::{composer::TEXT, draft::Shown};

/// How far the end of a box reaches past its text, in em like every number here.
const END: f64 = 0.4;
/// How wide the place of a value is that is not written yet, and at the end of a line.
const SLOT: f64 = 1.0;
const SLOT_AT_END: f64 = 2.0;
/// How far a box reaches out of the line it begins.
const LINE_START: f64 = 0.25;
/// What stays free between two boxes that have less room than they want.
const LEAST_GAP: f64 = 0.12;
/// What is between two boxes that have all the room they want.
const GAP: f64 = 0.7;
const GAP_AFTER_SLOT: f64 = 0.6;
/// What stays free before a name that is not written after another box.
const GAP_BEFORE_NAME: f64 = 0.25;

/// A piece of the text in one colour.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Bit {
    text: String,
    is_mention: bool,
    /// The colon after a name, which nobody sees.
    is_colon: bool,
}

/// Pieces that are drawn together.
#[derive(Debug, Clone, PartialEq)]
enum Block {
    Plain(Vec<Bit>),
    /// A name, which reaches so far to the left.
    Name(f64, Vec<Bit>),
    /// A value, which reaches so far to the right.
    Value(f64, Vec<Bit>),
    /// The place of a value that is not written yet, and how wide it is.
    Slot(f64),
}

/// How far the ends of a box reach.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Room {
    name: f64,
    /// Of the value, or how wide its place is if there is none.
    value: f64,
}

/// About how wide spaces are in the text of the field.
fn width(spaces: &str) -> f64 {
    let widths = spaces.chars().map(|space| match space {
        '\u{2002}' => 0.5,
        '\u{2003}' => 1.0,
        '\u{2009}' => 0.2,
        _ => 0.28,
    });
    widths.sum()
}

fn is_space(letter: char) -> bool {
    letter != '\n' && letter.is_whitespace()
}

/// How far every box can reach. Spaces that somebody wrote can be too narrow for two ends:
/// then both get a part of them.
fn rooms(text: &str, frames: &[Frame]) -> Vec<Room> {
    let mut rooms = vec![
        Room {
            name: END,
            value: END
        };
        frames.len()
    ];
    let mut is_after_box = false;
    for (index, frame) in frames.iter().enumerate() {
        if !is_after_box {
            let before = &text[..frame.name];
            let word = before.trim_end_matches(is_space);
            rooms[index].name = if word.is_empty() || word.ends_with('\n') {
                LINE_START
            } else {
                (width(&before[word.len()..]) - GAP_BEFORE_NAME).clamp(0.0, END)
            };
        }

        let is_empty = frame.end == frame.value;
        let wanted = if is_empty { SLOT } else { END };
        let after = &text[frame.end..];
        let rest = after.trim_start_matches(is_space);
        let free = width(&after[..after.len() - rest.len()]);
        let next = frames.get(index + 1);
        is_after_box = next.is_some_and(|next| next.name == text.len() - rest.len());
        rooms[index].value = if is_after_box {
            let gap = if is_empty { GAP_AFTER_SLOT } else { GAP };
            let has_room = free >= wanted + END + gap;
            let part = if has_room {
                1.0
            } else {
                ((free - LEAST_GAP) / (wanted + END)).clamp(0.0, 1.0)
            };
            rooms[index + 1].name = END * part;
            if is_empty && has_room {
                free - END - GAP_AFTER_SLOT
            } else {
                wanted * part
            }
        } else if rest.is_empty() || rest.starts_with('\n') {
            if is_empty { SLOT_AT_END } else { END }
        } else {
            (free - LEAST_GAP).clamp(0.0, wanted)
        };
    }
    rooms
}

/// The text cut where a name or a value begins or ends.
fn blocks(shown: &Shown, frames: &[Frame]) -> Vec<Block> {
    let rooms = rooms(&shown.text, frames);
    let mut cuts: Vec<_> = frames
        .iter()
        .flat_map(|it| [it.name, it.colon, it.value, it.end])
        .collect();
    let mut start = 0;
    for piece in &shown.pieces {
        cuts.push(start);
        start += piece.shown.len();
    }
    cuts.push(start);
    cuts.sort_unstable();
    cuts.dedup();

    let mut blocks = Vec::new();
    for (index, from) in cuts.iter().copied().enumerate() {
        let empty = frames
            .iter()
            .position(|it| it.value == from && it.end == from);
        if let Some(empty) = empty {
            blocks.push(Block::Slot(rooms[empty].value));
        }
        let Some(to) = cuts.get(index + 1).copied() else {
            break;
        };

        let frame = frames
            .iter()
            .position(|it| (it.name..it.end.max(it.value)).contains(&from));
        let bit = Bit {
            text: shown.text[from..to].to_owned(),
            is_mention: shown.is_mention(from),
            is_colon: frame.is_some_and(|it| (frames[it].colon..frames[it].value).contains(&from)),
        };
        let is_first = frame.is_some_and(|it| from == frames[it].name || from == frames[it].value);
        match (blocks.last_mut(), frame) {
            (Some(Block::Plain(bits)), None) => bits.push(bit),
            (Some(Block::Name(_, bits) | Block::Value(_, bits)), Some(_)) if !is_first => {
                bits.push(bit);
            }
            (_, None) => blocks.push(Block::Plain(vec![bit])),
            (_, Some(it)) if from < frames[it].value => {
                blocks.push(Block::Name(rooms[it].name, vec![bit]));
            }
            (_, Some(it)) => blocks.push(Block::Value(rooms[it].value, vec![bit])),
        }
    }
    blocks
}

/// The text behind the field. What is after its last line break needs a line too.
#[component]
pub(in crate::talk) fn Mirror(
    commands: Commands,
    draft: Memo<String>,
    shown: Memo<Shown>,
    scroll: f32,
) -> Element {
    let blocks = use_memo(move || {
        let shown = shown.read();
        blocks(&shown, &commands.frames(&draft.read(), &shown))
    });
    rsx! {
        div {
            "aria-hidden": "true",
            dir: "auto",
            class: "{TEXT} whitespace-pre-wrap [overflow-wrap:anywhere] text-txt-primary pointer-events-none select-none",
            style: "transform:translateY(-{scroll}px)",
            for (index , block) in blocks.read().iter().enumerate() {
                Fragment { key: "{index}",
                    match block {
                        Block::Plain(bits) => rsx! {
                            Bits { bits: bits.clone() }
                        },
                        Block::Name(room, bits) => rsx! {
                            span {
                                class: "bg-tint/[0.10] text-txt-secondary rounded-l-md",
                                style: "padding-left:{room}em;margin-left:-{room}em",
                                Bits { bits: bits.clone() }
                            }
                        },
                        Block::Value(room, bits) => rsx! {
                            span {
                                class: "bg-tint/[0.05] text-txt-primary rounded-r-md shadow-[inset_0_0_0_1px_rgb(var(--tint)/calc(0.25*var(--tint-strength)))]",
                                style: "padding-right:{room}em;margin-right:-{room}em",
                                Bits { bits: bits.clone() }
                            }
                        },
                        // It takes no width, but there is no box without a letter.
                        Block::Slot(room) => rsx! {
                            span {
                                class: "bg-tint/[0.03] rounded-r-md border border-l-0 border-dashed border-tint/25",
                                style: "padding-right:{room}em;margin-right:-{room}em",
                                "\u{200b}"
                            }
                        },
                    }
                }
            }
            "\u{200b}"
        }
    }
}

#[component]
fn Bits(bits: Vec<Bit>) -> Element {
    rsx! {
        for (index , bit) in bits.into_iter().enumerate() {
            span {
                key: "{index}",
                class: if bit.is_mention { "rounded bg-accent-primary/15 text-accent-primary" },
                class: if bit.is_colon { "text-transparent" },
                {bit.text}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `/roll sides:6 text:<two words>`, each value between `<` and `>`.
    fn framed(text: &str, marks: &[[usize; 4]]) -> (Shown, Vec<Frame>) {
        let shown = Shown::new(text, |_| Some("Ana".to_owned()), |_| None);
        let frames = marks.iter().map(|[name, colon, value, end]| Frame {
            name: *name,
            colon: *colon,
            value: *value,
            end: *end,
        });
        (shown, frames.collect())
    }

    fn drawn(blocks: &[Block]) -> Vec<String> {
        let text = |bits: &[Bit]| -> String { bits.iter().map(|it| it.text.as_str()).collect() };
        let blocks = blocks.iter().map(|block| match block {
            Block::Plain(bits) => text(bits),
            Block::Name(_, bits) => format!("[{}", text(bits)),
            Block::Value(_, bits) => format!("{}]", text(bits)),
            Block::Slot(_) => "_]".to_owned(),
        });
        blocks.collect()
    }

    #[test]
    fn a_text_without_values_is_one_block() {
        let (shown, frames) = framed("oi <@1>!", &[]);
        let blocks = blocks(&shown, &frames);
        assert_eq!(drawn(&blocks), ["oi @Ana!"]);
        let Block::Plain(bits) = &blocks[0] else {
            panic!("it is plain");
        };
        let mentions: Vec<_> = bits.iter().map(|it| it.is_mention).collect();
        assert_eq!(mentions, [false, true, false]);
    }

    #[test]
    fn a_name_and_its_value_are_two_halves() {
        let (shown, frames) = framed("/a who:Ana now", &[[3, 6, 7, 10]]);
        assert_eq!(
            drawn(&blocks(&shown, &frames)),
            ["/a ", "[who:", "Ana]", " now"]
        );
    }

    #[test]
    fn a_mention_keeps_its_colour_in_a_value() {
        let (shown, frames) = framed("/a who:<@1>", &[[3, 6, 7, 11]]);
        let blocks = blocks(&shown, &frames);
        assert_eq!(drawn(&blocks), ["/a ", "[who:", "@Ana]"]);
        let Some(Block::Value(_, bits)) = blocks.last() else {
            panic!("the last one is the value");
        };
        assert!(bits[0].is_mention);
    }

    #[test]
    fn a_value_that_is_not_written_has_a_place() {
        let (shown, frames) = framed("/a x:  y:", &[[3, 4, 5, 5], [7, 8, 9, 9]]);
        let blocks = blocks(&shown, &frames);
        assert_eq!(drawn(&blocks), ["/a ", "[x:", "_]", "  ", "[y:", "_]"]);
        assert_eq!(blocks.last(), Some(&Block::Slot(SLOT_AT_END)));
    }

    #[test]
    fn boxes_with_wide_spaces_between_them_have_all_the_room_they_want() {
        let text = "/a\u{2003}x:1\u{2003}\u{2002}y:";
        let (first, second) = (5, 5 + 3 + 6);
        let marks = [
            [first, first + 1, first + 2, first + 3],
            [second, second + 1, second + 2, second + 2],
        ];
        let (shown, frames) = framed(text, &marks);
        let rooms = rooms(&shown.text, &frames);
        assert_eq!((rooms[0].name, rooms[0].value), (END, END));
        assert_eq!((rooms[1].name, rooms[1].value), (END, SLOT_AT_END));
    }

    #[test]
    fn boxes_with_one_space_between_them_do_not_touch() {
        let (shown, frames) = framed("/a x:1 y:2", &[[3, 4, 5, 6], [7, 8, 9, 10]]);
        let rooms = rooms(&shown.text, &frames);
        let used = rooms[0].value + rooms[1].name;
        assert!((used - (width(" ") - LEAST_GAP)).abs() < 1e-9);
    }

    #[test]
    fn a_box_does_not_reach_over_a_word() {
        let (shown, frames) = framed("/a\nx:1 b", &[[3, 4, 5, 6]]);
        let rooms = rooms(&shown.text, &frames);
        assert_eq!(rooms[0].name, LINE_START);
        assert!(rooms[0].value < width(" "));
    }
}
