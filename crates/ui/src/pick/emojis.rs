//! All emojis, by kind and by what they show.

use std::rc::Rc;

use dioxus::{html::geometry::PixelsVector2D, prelude::*};

use super::{CROSS, frequent::Frequent};
use crate::{
    host::use_host,
    layers::use_layers,
    layout::use_layout,
    parts::Icon,
    text::emoji::{Emoji, KINDS, of_kind, search},
    texts::use_texts,
};

const FREQUENT_ROWS: usize = 2;
const MOST_FOUND: usize = 90;
/// Beside the rows, with room for the bar that moves them.
const BESIDE: f64 = 28.0;
/// How many rows more than one can see are there, so that none is missing while the list
/// moves.
const SPARE: usize = 4;

/// In a box of 20.
const LOUPE: &str = "M12.9 14.32a8 8 0 1 1 1.41-1.41l5.35 5.33-1.42 1.42-5.33-5.34zM8 14A6 6 0 1 0 8 2a6 6 0 0 0 0 12z";
const TONES: [&str; 6] = [
    "#ffc93a", "#ffdab7", "#e7b98f", "#c88c61", "#a46134", "#5d4437",
];
/// Those that were chosen most, and then the [`KINDS`].
const ICONS: [(&str, &str); 9] = [
    (
        "frequent",
        "M13 4h-2l-.001 7H9v2h2v2h2v-2h4v-2h-4zM12 0C5.373 0 0 5.373 0 12s5.373 12 12 12 12-5.373 12-12S18.627 0 12 0m0 22C6.486 22 2 17.514 2 12S6.486 2 12 2s10 4.486 10 10-4.486 10-10 10",
    ),
    (
        "people",
        "M12 0C5.373 0 0 5.373 0 12s5.373 12 12 12 12-5.373 12-12S18.627 0 12 0m0 22C6.486 22 2 17.514 2 12S6.486 2 12 2s10 4.486 10 10-4.486 10-10 10M8 7a2 2 0 1 0-.001 3.999A2 2 0 0 0 8 7M16 7a2 2 0 1 0-.001 3.999A2 2 0 0 0 16 7M15.232 15c-.693 1.195-1.87 2-3.349 2-1.477 0-2.655-.805-3.347-2H15m3-2H6a6 6 0 1 0 12 0",
    ),
    (
        "nature",
        "M15.5 8a1.5 1.5 0 1 0 .001 3.001A1.5 1.5 0 0 0 15.5 8M8.5 8a1.5 1.5 0 1 0 .001 3.001A1.5 1.5 0 0 0 8.5 8M18.933 0h-.027c-.97 0-2.138.787-3.018 1.497-1.274-.374-2.612-.51-3.887-.51-1.285 0-2.616.133-3.874.517C7.245.79 6.069 0 5.093 0h-.027C3.352 0 .07 2.67.002 7.026c-.039 2.479.276 4.238 1.04 5.013.254.258.882.677 1.295.882.191 3.177.922 5.238 2.536 6.38.897.637 2.187.949 3.2 1.102C8.04 20.6 8 20.795 8 21c0 1.773 2.35 3 4 3 1.648 0 4-1.227 4-3 0-.201-.038-.393-.072-.586 2.573-.385 5.435-1.877 5.925-7.587.396-.22.887-.568 1.104-.788.763-.774 1.079-2.534 1.04-5.013C23.929 2.67 20.646 0 18.933 0M3.223 9.135c-.237.281-.837 1.155-.884 1.238-.15-.41-.368-1.349-.337-3.291.051-3.281 2.478-4.972 3.091-5.031.256.015.731.27 1.265.646-1.11 1.171-2.275 2.915-2.352 5.125-.133.546-.398.858-.783 1.313M12 22c-.901 0-1.954-.693-2-1 0-.654.475-1.236 1-1.602V20a1 1 0 1 0 2 0v-.602c.524.365 1 .947 1 1.602-.046.307-1.099 1-2 1m3-3.48v.02a4.752 4.752 0 0 0-1.262-1.02c1.092-.516 2.239-1.334 2.239-2.217 0-1.842-1.781-2.195-3.977-2.195-2.196 0-3.978.354-3.978 2.195 0 .883 1.148 1.701 2.238 2.217A4.8 4.8 0 0 0 9 18.539v-.025c-1-.076-2.182-.281-2.973-.842-1.301-.92-1.838-3.045-1.853-6.478l.023-.041c.496-.826 1.49-1.45 1.804-3.102 0-2.047 1.357-3.631 2.362-4.522C9.37 3.178 10.555 3 11.948 3c1.447 0 2.685.192 3.733.57 1 .9 2.316 2.465 2.316 4.48.313 1.651 1.307 2.275 1.803 3.102.035.058.068.117.102.178-.059 5.967-1.949 7.01-4.902 7.19m6.628-8.202c-.037-.065-.074-.13-.113-.195a7.587 7.587 0 0 0-.739-.987c-.385-.455-.648-.768-.782-1.313-.076-2.209-1.241-3.954-2.353-5.124.531-.376 1.004-.63 1.261-.647.636.071 3.044 1.764 3.096 5.031.027 1.81-.347 3.218-.37 3.235",
    ),
    (
        "foods",
        "M17 4.978c-1.838 0-2.876.396-3.68.934.513-1.172 1.768-2.934 4.68-2.934a1 1 0 0 0 0-2c-2.921 0-4.629 1.365-5.547 2.512-.064.078-.119.162-.18.244C11.73 1.838 10.798.023 9.207.023 8.579.022 7.85.306 7 .978 5.027 2.54 5.329 3.902 6.492 4.999 3.609 5.222 0 7.352 0 12.969c0 4.582 4.961 11.009 9 11.009 1.975 0 2.371-.486 3-1 .629.514 1.025 1 3 1 4.039 0 9-6.418 9-11 0-5.953-4.055-8-7-8M8.242 2.546c.641-.508.943-.523.965-.523.426.169.975 1.405 1.357 3.055-1.527-.629-2.741-1.352-2.98-1.846.059-.112.241-.356.658-.686M15 21.978c-1.08 0-1.21-.109-1.559-.402l-.176-.146c-.367-.302-.816-.452-1.266-.452s-.898.15-1.266.452l-.176.146c-.347.292-.477.402-1.557.402-2.813 0-7-5.389-7-9.009 0-5.823 4.488-5.991 5-5.991 1.939 0 2.484.471 3.387 1.251l.323.276a1.995 1.995 0 0 0 2.58 0l.323-.276c.902-.78 1.447-1.251 3.387-1.251.512 0 5 .168 5 6 0 3.617-4.187 9-7 9",
    ),
    (
        "activity",
        "M12 0C5.373 0 0 5.372 0 12c0 6.627 5.373 12 12 12 6.628 0 12-5.373 12-12 0-6.628-5.372-12-12-12m9.949 11H17.05c.224-2.527 1.232-4.773 1.968-6.113A9.966 9.966 0 0 1 21.949 11M13 11V2.051a9.945 9.945 0 0 1 4.432 1.564c-.858 1.491-2.156 4.22-2.392 7.385H13zm-2 0H8.961c-.238-3.165-1.536-5.894-2.393-7.385A9.95 9.95 0 0 1 11 2.051V11zm0 2v8.949a9.937 9.937 0 0 1-4.432-1.564c.857-1.492 2.155-4.221 2.393-7.385H11zm4.04 0c.236 3.164 1.534 5.893 2.392 7.385A9.92 9.92 0 0 1 13 21.949V13h2.04zM4.982 4.887C5.718 6.227 6.726 8.473 6.951 11h-4.9a9.977 9.977 0 0 1 2.931-6.113M2.051 13h4.9c-.226 2.527-1.233 4.771-1.969 6.113A9.972 9.972 0 0 1 2.051 13m16.967 6.113c-.735-1.342-1.744-3.586-1.968-6.113h4.899a9.961 9.961 0 0 1-2.931 6.113",
    ),
    (
        "places",
        "M6.5 12C5.122 12 4 13.121 4 14.5S5.122 17 6.5 17 9 15.879 9 14.5 7.878 12 6.5 12m0 3c-.275 0-.5-.225-.5-.5s.225-.5.5-.5.5.225.5.5-.225.5-.5.5M17.5 12c-1.378 0-2.5 1.121-2.5 2.5s1.122 2.5 2.5 2.5 2.5-1.121 2.5-2.5-1.122-2.5-2.5-2.5m0 3c-.275 0-.5-.225-.5-.5s.225-.5.5-.5.5.225.5.5-.225.5-.5.5M22.482 9.494l-1.039-.346L21.4 9h.6c.552 0 1-.439 1-.992 0-.006-.003-.008-.003-.008H23c0-1-.889-2-1.984-2h-.642l-.731-1.717C19.262 3.012 18.091 2 16.764 2H7.236C5.909 2 4.738 3.012 4.357 4.283L3.626 6h-.642C1.889 6 1 7 1 8h.003S1 8.002 1 8.008C1 8.561 1.448 9 2 9h.6l-.043.148-1.039.346a2.001 2.001 0 0 0-1.359 2.097l.751 7.508a1 1 0 0 0 .994.901H3v1c0 1.103.896 2 2 2h2c1.104 0 2-.897 2-2v-1h6v1c0 1.103.896 2 2 2h2c1.104 0 2-.897 2-2v-1h1.096a.999.999 0 0 0 .994-.901l.751-7.508a2.001 2.001 0 0 0-1.359-2.097M6.273 4.857C6.402 4.43 6.788 4 7.236 4h9.527c.448 0 .834.43.963.857L19.313 9H4.688l1.585-4.143zM7 21H5v-1h2v1zm12 0h-2v-1h2v1zm2.189-3H2.811l-.662-6.607L3 11h18l.852.393L21.189 18z",
    ),
    (
        "objects",
        "M12 0a9 9 0 0 0-5 16.482V21s2.035 3 5 3 5-3 5-3v-4.518A9 9 0 0 0 12 0zm0 2c3.86 0 7 3.141 7 7s-3.14 7-7 7-7-3.141-7-7 3.14-7 7-7zM9 17.477c.94.332 1.946.523 3 .523s2.06-.19 3-.523v.834c-.91.436-1.925.689-3 .689a6.924 6.924 0 0 1-3-.69v-.833zm.236 3.07A8.854 8.854 0 0 0 12 21c.965 0 1.888-.167 2.758-.451C14.155 21.173 13.153 22 12 22c-1.102 0-2.117-.789-2.764-1.453zM14.745 12.449h-.004c-.852-.024-1.188-.858-1.577-1.824-.421-1.061-.703-1.561-1.182-1.566h-.009c-.481 0-.783.497-1.235 1.537-.436.982-.801 1.811-1.636 1.791l-.276-.043c-.565-.171-.853-.691-1.284-1.794-.125-.313-.202-.632-.27-.913-.051-.213-.127-.53-.195-.634C7.067 9.004 7.039 9 6.99 9A1 1 0 0 1 7 7h.01c1.662.017 2.015 1.373 2.198 2.134.486-.981 1.304-2.058 2.797-2.075 1.531.018 2.28 1.153 2.731 2.141l.002-.008C14.944 8.424 15.327 7 16.979 7h.032A1 1 0 1 1 17 9h-.011c-.149.076-.256.474-.319.709a6.484 6.484 0 0 1-.311.951c-.429.973-.79 1.789-1.614 1.789",
    ),
    (
        "symbols",
        "M0 0h11v2H0zM4 11h3V6h4V4H0v2h4zM15.5 17c1.381 0 2.5-1.116 2.5-2.493s-1.119-2.493-2.5-2.493S13 13.13 13 14.507 14.119 17 15.5 17m0-2.986c.276 0 .5.222.5.493 0 .272-.224.493-.5.493s-.5-.221-.5-.493.224-.493.5-.493M21.5 19.014c-1.381 0-2.5 1.116-2.5 2.493S20.119 24 21.5 24s2.5-1.116 2.5-2.493-1.119-2.493-2.5-2.493m0 2.986a.497.497 0 0 1-.5-.493c0-.271.224-.493.5-.493s.5.222.5.493a.497.497 0 0 1-.5.493M22 13l-9 9 1.513 1.5 8.99-9.009zM17 11c2.209 0 4-1.119 4-2.5V2s.985-.161 1.498.949C23.01 4.055 23 6 23 6s1-1.119 1-3.135C24-.02 21 0 21 0h-2v6.347A5.853 5.853 0 0 0 17 6c-2.209 0-4 1.119-4 2.5s1.791 2.5 4 2.5M10.297 20.482l-1.475-1.585a47.54 47.54 0 0 1-1.442 1.129c-.307-.288-.989-1.016-2.045-2.183.902-.836 1.479-1.466 1.729-1.892s.376-.871.376-1.336c0-.592-.273-1.178-.818-1.759-.546-.581-1.329-.871-2.349-.871-1.008 0-1.79.293-2.344.879-.556.587-.832 1.181-.832 1.784 0 .813.419 1.748 1.256 2.805-.847.614-1.444 1.208-1.794 1.784a3.465 3.465 0 0 0-.523 1.833c0 .857.308 1.56.924 2.107.616.549 1.423.823 2.42.823 1.173 0 2.444-.379 3.813-1.137L8.235 24h2.819l-2.09-2.383 1.333-1.135zm-6.736-6.389a1.02 1.02 0 0 1 .73-.286c.31 0 .559.085.747.254a.849.849 0 0 1 .283.659c0 .518-.419 1.112-1.257 1.784-.536-.651-.805-1.231-.805-1.742a.901.901 0 0 1 .302-.669M3.74 22c-.427 0-.778-.116-1.057-.349-.279-.232-.418-.487-.418-.766 0-.594.509-1.288 1.527-2.083.968 1.134 1.717 1.946 2.248 2.438-.921.507-1.686.76-2.3.76",
    ),
    (
        "flags",
        "M0 0l6.084 24H8L1.916 0zM21 5h-4l-1-4H4l3 12h3l1 4h13L21 5zM6.563 3h7.875l2 8H8.563l-2-8zm8.832 10l-2.856 1.904L12.063 13h3.332zM19 13l-1.5-6h1.938l2 8H16l3-2z",
    ),
];

/// How the emojis are set out.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Grid {
    per_row: usize,
    /// How high a row is, and a title.
    row: f64,
}

impl Grid {
    const SMALL: Self = Self {
        per_row: 10,
        row: 32.0,
    };
    /// As wide as the small one, for a finger.
    const LARGE: Self = Self {
        per_row: 8,
        row: 40.0,
    };

    /// For a finger, over the whole `width` of a phone.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "no screen is that wide, and there is always one"
    )]
    fn across(width: f64) -> Self {
        let per_row = ((width - BESIDE) / Self::LARGE.row).max(1.0) as usize;
        Self {
            per_row,
            ..Self::LARGE
        }
    }

    /// How far down a row begins.
    #[expect(clippy::cast_precision_loss, reason = "there are few rows")]
    fn top_of(self, row: usize) -> f64 {
        row as f64 * self.row
    }

    /// Which row is so far down.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "nothing is above the first, and there are few"
    )]
    fn row_at(self, top: f64) -> usize {
        (top / self.row) as usize
    }
}

fn use_grid() -> Memo<Grid> {
    let (layout, layers) = (use_layout(), use_layers());
    use_memo(move || {
        if layout.is_pocket() {
            Grid::across(layers.size().width)
        } else if layout.is_touched() {
            Grid::LARGE
        } else {
            Grid::SMALL
        }
    })
}

/// A part of the list with a title.
#[derive(Debug, Clone, PartialEq)]
struct Section {
    /// The key of its title.
    name: &'static str,
    emojis: Vec<&'static Emoji>,
    /// The row of its title.
    start: usize,
    per_row: usize,
}

impl Section {
    fn end(&self) -> usize {
        self.start + 1 + self.emojis.len().div_ceil(self.per_row)
    }
}

fn sections(
    parts: impl IntoIterator<Item = (&'static str, Vec<&'static Emoji>)>,
    per_row: usize,
) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for (name, emojis) in parts {
        let start = sections.last().map_or(0, Section::end);
        sections.push(Section {
            name,
            emojis,
            start,
            per_row,
        });
    }
    sections
}

/// What is in a row.
#[derive(Debug, Clone, PartialEq)]
enum Line {
    Title(&'static str),
    Emojis(Vec<&'static Emoji>),
}

fn line(sections: &[Section], row: usize) -> Option<Line> {
    let section = sections.iter().find(|section| row < section.end())?;
    let Some(row) = row.checked_sub(section.start + 1) else {
        return Some(Line::Title(section.name));
    };
    let emojis = section.emojis.chunks(section.per_row).nth(row)?;
    Some(Line::Emojis(emojis.to_vec()))
}

/// An emoji in the list, by its row and its place there.
type Spot = (usize, usize);

/// The next one in this direction, which can be in another section.
fn step(sections: &[Section], from: Option<Spot>, key: NamedKey) -> Option<Spot> {
    let length = |row| match line(sections, row) {
        Some(Line::Emojis(emojis)) => emojis.len(),
        _ => 0,
    };
    let rows = sections.last().map_or(0, Section::end);
    let down = |from: usize| (from..rows).find(|row| length(*row) > 0);
    let up = |to: usize| (0..to).rev().find(|row| length(*row) > 0);
    let Some((row, column)) = from else {
        return down(0).map(|row| (row, 0));
    };
    let next = match key {
        NamedKey::ArrowRight if column + 1 < length(row) => Some((row, column + 1)),
        NamedKey::ArrowRight => down(row + 1).map(|row| (row, 0)),
        NamedKey::ArrowLeft if column > 0 => Some((row, column - 1)),
        NamedKey::ArrowLeft => up(row).map(|row| (row, length(row) - 1)),
        NamedKey::ArrowDown => down(row + 1).map(|row| (row, column.min(length(row) - 1))),
        NamedKey::ArrowUp => up(row).map(|row| (row, column.min(length(row) - 1))),
        _ => None,
    };
    next.or(from)
}

/// Chooses an emoji. Stays open: whoever shows it decides.
#[component]
pub(super) fn EmojiPicker(onpick: Callback<String>) -> Element {
    let texts = use_texts();
    let host = use_host();
    let mut frequent = use_signal(|| Frequent::load(&*host));
    let mut words = use_signal(String::new);
    let mut chosen = use_signal(|| None::<Spot>);
    let mut list = use_signal(|| None::<Rc<MountedData>>);
    let mut scrolled = use_signal(|| 0.0_f64);
    let mut height = use_signal(|| 300.0_f64);
    let mut is_choosing_tone = use_signal(|| false);

    // Those that are used most stay where they are while the picker is open.
    let grid = use_grid();
    let best = use_hook(|| {
        let most = grid.peek().per_row * FREQUENT_ROWS;
        Rc::<[_]>::from(frequent.write().best(most))
    });
    let all = use_memo(move || {
        let kinds = (0..KINDS.len()).map(|kind| (KINDS[kind], of_kind(kind).collect()));
        let parts = [("frequent", best.to_vec())].into_iter().chain(kinds);
        Rc::new(sections(parts, grid().per_row))
    });
    let shown = use_memo(move || {
        let words = words.read();
        if words.trim().is_empty() {
            all()
        } else {
            let found = [("search", search(&words, MOST_FOUND))];
            Rc::new(sections(found, grid().per_row))
        }
    });

    let mut scroll_to = move |top: f64| {
        scrolled.set(top);
        if let Some(list) = list.peek().clone() {
            spawn(async move {
                // Fails only if the picker is gone already.
                let _ = list
                    .scroll(PixelsVector2D::new(0.0, top), ScrollBehavior::Instant)
                    .await;
            });
        }
    };
    let keep = use_callback(move |change: Box<dyn FnOnce(&mut Frequent)>| {
        change(&mut frequent.write());
        frequent.peek().save(&*host);
    });
    let pick = use_callback(move |emoji: &'static Emoji| {
        keep.call(Box::new(|it| it.add(emoji)));
        onpick.call(emoji.toned(frequent.peek().tone).to_owned());
    });

    let sections = shown.read();
    let grid = grid();
    let rows = sections.last().map_or(0, Section::end);
    let first = grid.row_at(scrolled());
    let last = grid.row_at(scrolled() + height());
    let visible = first.saturating_sub(SPARE)..(last + 1 + SPARE).min(rows);
    let here = sections
        .iter()
        .rposition(|section| section.start <= first)
        .unwrap_or(0);
    let is_searching = sections.first().is_some_and(|it| it.name == "search");
    let is_empty = sections.iter().all(|section| section.emojis.is_empty());
    let title = |name: &str| texts.get(&format!("native:emoji.categories.{name}"));
    // The title of the section one is in stays, until the next one pushes it away.
    let pushed = sections.get(here + 1).map_or(0.0, |next| {
        (grid.top_of(next.start) - scrolled() - grid.row).min(0.0)
    });
    let starts: Vec<f64> = sections.iter().map(|it| grid.top_of(it.start)).collect();
    let tone = frequent.read().tone;
    let width = grid.top_of(grid.per_row);
    let is_pocket = use_layout().is_pocket();
    rsx! {
        div {
            class: "emoji-picker",
            class: if is_pocket { "emoji-picker-wide" },
            style: "--emoji-cell:{grid.row}px",
            onkeydown: move |event| {
                let key = event.key();
                if key != Key::Named(NamedKey::Escape) {
                    // Nothing else on the page is meant.
                    event.stop_propagation();
                }
                let Key::Named(key) = key else {
                    return;
                };
                let now = *chosen.peek();
                let sections = shown.peek();
                match key {
                    NamedKey::ArrowDown | NamedKey::ArrowUp => {}
                    NamedKey::ArrowLeft | NamedKey::ArrowRight if now.is_some() => {}
                    NamedKey::Enter => {
                        event.prevent_default();
                        let picked = now.and_then(|(row, column)| match line(&sections, row)? {
                            Line::Emojis(emojis) => emojis.get(column).copied(),
                            Line::Title(_) => None,
                        });
                        drop(sections);
                        if let Some(picked) = picked {
                            pick.call(picked);
                        }
                        return;
                    }
                    _ => return,
                }
                event.prevent_default();
                let next = step(&sections, now, key);
                drop(sections);
                chosen.set(next);
                if let Some((row, _)) = next {
                    let top = grid.top_of(row);
                    // Not below the title that stays.
                    let (from, to) = (*scrolled.peek() + grid.row, *scrolled.peek() + *height.peek());
                    if top < from {
                        scroll_to((top - grid.row).max(0.0));
                    } else if top + grid.row > to {
                        scroll_to(top + grid.row - *height.peek());
                    }
                }
            },
            div { class: "px-3 pt-[10px] flex items-center shrink-0",
                div { class: "relative flex-1 min-w-0",
                    input {
                        r#type: "text",
                        class: "emoji-search",
                        value: "{words}",
                        placeholder: texts.get("native:emoji.search"),
                        "aria-label": texts.get("native:emoji.search"),
                        oninput: move |event| {
                            words.set(event.value());
                            let is_empty = event.value().trim().is_empty();
                            chosen.set(step(&shown.read(), None, NamedKey::ArrowDown).filter(|_| !is_empty));
                            scroll_to(0.0);
                        },
                    }
                    span { class: "emoji-search-icon left-[10px] pointer-events-none",
                        Icon { shape: LOUPE, size: 15, of: 20 }
                    }
                    if is_searching {
                        button {
                            r#type: "button",
                            class: "emoji-search-icon right-[10px]",
                            "aria-label": texts.get("common:actions.clear"),
                            onclick: move |_| {
                                words.set(String::new());
                                chosen.set(None);
                                scroll_to(0.0);
                            },
                            Icon { shape: CROSS, size: 14, of: 20 }
                        }
                    }
                }
                button {
                    r#type: "button",
                    class: "emoji-button shrink-0",
                    "aria-label": texts.get("native:emoji.skin.choose"),
                    title: texts.get("native:emoji.skin.choose"),
                    onclick: move |_| is_choosing_tone.toggle(),
                    span { class: "emoji-tone", style: "background-color:{TONES[tone]}" }
                }
            }
            if is_choosing_tone() {
                Tones {
                    chosen: tone,
                    onchoose: move |tone| {
                        keep.call(Box::new(move |it| it.tone = tone));
                        is_choosing_tone.set(false);
                    },
                }
            }
            div { class: "relative flex-1 min-h-0 overflow-hidden",
                div {
                    class: "h-full overflow-y-auto scrollbar-thin pl-3",
                    onmounted: move |event| list.set(Some(event.data())),
                    onscroll: move |event| scrolled.set(event.scroll_top()),
                    onresize: move |event| {
                        if let Ok(size) = event.get_border_box_size() {
                            height.set(size.height);
                        }
                    },
                    div {
                        class: "relative",
                        style: "width:{width}px;height:{grid.top_of(rows)}px",
                        for (row , line) in visible.filter_map(|row| Some((row, line(&sections, row)?))) {
                            div {
                                key: "{row}",
                                class: "absolute left-0 w-full",
                                style: "top:{grid.top_of(row)}px",
                                match line {
                                    Line::Title(name) => rsx! {
                                        div { class: "emoji-title", {title(name)} }
                                    },
                                    Line::Emojis(emojis) => rsx! {
                                        div { class: "flex",
                                            for (column , emoji) in emojis.into_iter().enumerate() {
                                                button {
                                                    key: "{column}",
                                                    r#type: "button",
                                                    class: "emoji-button",
                                                    class: if chosen() == Some((row, column)) { "emoji-button-chosen" },
                                                    title: emoji.shows,
                                                    "aria-label": emoji.shows,
                                                    onclick: move |_| pick.call(emoji),
                                                    {emoji.toned(tone)}
                                                }
                                            }
                                        }
                                    },
                                }
                            }
                        }
                    }
                }
                if let Some(section) = sections.get(here) {
                    div {
                        class: "emoji-title absolute top-0 left-3 pointer-events-none",
                        style: "width:{width}px;transform:translateY({pushed}px)",
                        {title(section.name)}
                    }
                }
                if is_empty {
                    p { class: "absolute left-3 top-8 p-1.5 pointer-events-none",
                        {texts.get("native:emoji.noResults")}
                    }
                }
            }
            div { class: "emoji-kinds shrink-0",
                for (index , (name , shape)) in ICONS.into_iter().enumerate() {
                    button {
                        key: "{name}",
                        r#type: "button",
                        class: "emoji-kind",
                        class: if index == here && !is_searching { "emoji-kind-open" },
                        title: title(name),
                        "aria-label": title(name),
                        onclick: {
                            let top = starts.get(index).copied();
                            move |_| {
                                if is_searching {
                                    words.set(String::new());
                                }
                                chosen.set(None);
                                scroll_to(top.unwrap_or_default());
                            }
                        },
                        Icon { shape, size: 18 }
                        if index == here && !is_searching {
                            span { class: "emoji-kind-bar" }
                        }
                    }
                }
            }
        }
    }
}

/// Chooses the colour of the skin.
#[component]
fn Tones(chosen: usize, onchoose: Callback<usize>) -> Element {
    let texts = use_texts();
    rsx! {
        div {
            class: "emoji-tones",
            role: "radiogroup",
            "aria-label": texts.get("native:emoji.skin.choose"),
            for (tone , color) in TONES.into_iter().enumerate() {
                button {
                    key: "{tone}",
                    r#type: "button",
                    role: "radio",
                    "aria-checked": "{tone == chosen}",
                    class: "emoji-tone-choice",
                    style: if tone == chosen { "box-shadow:0 0 0 2px rgb(var(--accent-primary))" },
                    onclick: move |_| onchoose.call(tone),
                    span { class: "emoji-tone", style: "background-color:{color}" }
                    {texts.get(&format!("native:emoji.skin.tone{}", tone + 1))}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn two_sections() -> Vec<Section> {
        let faces = |count| of_kind(0).take(count).collect();
        sections([("one", faces(12)), ("two", faces(3))], 10)
    }

    #[test]
    fn a_section_is_its_title_and_rows_of_ten() {
        let sections = two_sections();

        assert_eq!(line(&sections, 0), Some(Line::Title("one")));
        assert!(matches!(line(&sections, 1), Some(Line::Emojis(it)) if it.len() == 10));
        assert!(matches!(line(&sections, 2), Some(Line::Emojis(it)) if it.len() == 2));
        assert_eq!(line(&sections, 3), Some(Line::Title("two")));
        assert!(matches!(line(&sections, 4), Some(Line::Emojis(it)) if it.len() == 3));
        assert_eq!(line(&sections, 5), None);
    }

    #[rstest]
    #[case::the_first(None, NamedKey::ArrowDown, (1, 0))]
    #[case::next_row((1, 9), NamedKey::ArrowRight, (2, 0))]
    #[case::over_a_title((2, 1), NamedKey::ArrowDown, (4, 1))]
    #[case::a_shorter_row((1, 8), NamedKey::ArrowDown, (2, 1))]
    #[case::back_over_a_title((4, 0), NamedKey::ArrowLeft, (2, 1))]
    #[case::the_top((1, 4), NamedKey::ArrowUp, (1, 4))]
    #[case::the_end((4, 2), NamedKey::ArrowRight, (4, 2))]
    fn the_arrows_go_from_emoji_to_emoji(
        #[case] from: impl Into<Option<Spot>>,
        #[case] key: NamedKey,
        #[case] to: Spot,
    ) {
        assert_eq!(step(&two_sections(), from.into(), key), Some(to));
    }

    #[rstest]
    #[case::a_phone(412.0, 9)]
    #[case::a_small_one(320.0, 7)]
    #[case::no_room(10.0, 1)]
    fn a_phone_has_as_many_in_a_row_as_fit(#[case] width: f64, #[case] expected: usize) {
        assert_eq!(Grid::across(width).per_row, expected);
    }

    #[test]
    fn a_row_begins_where_the_one_before_it_ends() {
        assert!((Grid::LARGE.top_of(3) - 120.0).abs() < f64::EPSILON);
        assert_eq!(Grid::LARGE.row_at(119.0), 2);
        assert_eq!(Grid::SMALL.row_at(64.0), 2);
    }

    #[test]
    fn where_nothing_is_there_is_no_next() {
        assert_eq!(
            step(&sections([("one", vec![])], 10), None, NamedKey::ArrowDown),
            None
        );
    }
}
