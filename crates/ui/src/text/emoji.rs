//! Emojis, and their names: `:wave:` is 👋.
//!
//! Text stays as it was written. A name becomes its emoji where it is shown, so that all
//! clients show the same. Names are those of the picker (emoji-mart), then those Discord
//! has besides, then both with Discord's endings for skin tones, such as `_tone3`.

use std::{borrow::Cow, collections::HashMap, ops::Range, sync::LazyLock};

const ALIASES: &str = "aliases";
const TONES: [&str; 5] = ["light", "medium_light", "medium", "medium_dark", "dark"];
/// What makes a symbol an emoji. Not everybody writes it.
const VARIATION: char = '\u{fe0f}';

/// The kinds of emojis, in the order of the picker.
pub(crate) const KINDS: [&str; 8] = [
    "people", "nature", "foods", "activity", "places", "objects", "symbols", "flags",
];

/// An emoji of the picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Emoji {
    /// Its first name.
    pub(crate) name: &'static str,
    /// What it shows, in English.
    pub(crate) shows: &'static str,
    /// Which of the [`KINDS`] it is.
    kind: usize,
    /// Everything it can be found by, each after a comma.
    words: String,
    /// The emoji without a skin tone, then in the five there are, if there are any.
    skins: Vec<&'static str>,
}

impl Emoji {
    /// The emoji in a skin tone, 0 for none.
    fn in_tone(&self, tone: usize) -> Option<&'static str> {
        self.skins.get(tone).copied()
    }

    /// The emoji in a skin tone if it has some.
    pub(crate) fn toned(&self, tone: usize) -> &'static str {
        self.in_tone(tone)
            .or_else(|| self.in_tone(0))
            .unwrap_or_default()
    }
}

/// All emojis of one of the [`KINDS`].
pub(crate) fn of_kind(kind: usize) -> impl Iterator<Item = &'static Emoji> {
    TABLE.emojis.iter().filter(move |emoji| emoji.kind == kind)
}

/// The emoji of the picker with this name.
pub(crate) fn by_name(name: &str) -> Option<&'static Emoji> {
    let index = TABLE.by_name.get(normal(name).as_ref())?;
    Some(&TABLE.emojis[*index])
}

/// The emojis all of `words` are about, the best ones first.
pub(crate) fn search(words: &str, most: usize) -> Vec<&'static Emoji> {
    let words = words.to_lowercase();
    let mut wanted: Vec<&str> = Vec::new();
    for word in words.split([' ', '\t', '|', ',']) {
        if !word.is_empty() && !wanted.contains(&word) {
            wanted.push(word);
        }
    }
    let Some((last, others)) = wanted.split_last() else {
        return Vec::new();
    };
    let is_about = |emoji: &Emoji, word: &str| emoji.words.find(&format!(",{word}"));
    let mut found: Vec<(usize, &'static Emoji)> = TABLE
        .emojis
        .iter()
        .filter(|emoji| others.iter().all(|word| is_about(emoji, word).is_some()))
        .filter_map(|emoji| {
            // The name itself is best, then what is found early.
            let place = is_about(emoji, last)? + 1;
            Some((if emoji.name == *last { 0 } else { place }, emoji))
        })
        .collect();
    found.sort_by_key(|(place, emoji)| (*place, emoji.name));
    found.into_iter().take(most).map(|(_, it)| it).collect()
}

struct Table {
    emojis: Vec<Emoji>,
    /// By name, in which `-` is `_`.
    by_name: HashMap<Cow<'static, str>, usize>,
    /// By the emoji itself, without what makes it one.
    by_emoji: HashMap<String, usize>,
    /// Discord's names.
    aliases: HashMap<&'static str, &'static str>,
}

static TABLE: LazyLock<Table> =
    LazyLock::new(|| Table::read(include_str!("../../assets/emoji.tsv")));

impl Table {
    fn read(text: &'static str) -> Self {
        let mut table = Self {
            emojis: Vec::new(),
            by_name: HashMap::new(),
            by_emoji: HashMap::new(),
            aliases: HashMap::new(),
        };
        let (emojis, aliases) = text
            .split_once(&format!("#{ALIASES}\n"))
            .unwrap_or((text, ""));
        let mut kind = 0;
        for line in emojis.lines() {
            match line.strip_prefix('#') {
                Some(name) => {
                    let found = KINDS.iter().position(|kind| *kind == name);
                    kind = found.unwrap_or(kind);
                }
                None => table.add(line, kind),
            }
        }
        table.aliases = aliases
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
        table
    }

    fn add(&mut self, line: &'static str, kind: usize) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [name, others, shows, about, skins] = fields[..] else {
            return;
        };
        let index = self.emojis.len();
        let skins: Vec<&str> = skins.split(' ').collect();
        if let Some(plain) = skins.first() {
            self.by_emoji.insert(without_variation(plain), index);
        }
        for name in others.split_whitespace().chain([name]) {
            self.by_name.insert(normal(name), index);
        }
        let title = shows.split(['-', '_', ' ', '|']);
        let words = [name]
            .into_iter()
            .chain(title)
            .chain(about.split(' '))
            .chain(skins.first().copied())
            .filter(|word| !word.is_empty())
            .fold(String::new(), |words, word| {
                words + "," + &word.to_lowercase()
            });
        self.emojis.push(Emoji {
            name,
            shows,
            kind,
            words,
            skins,
        });
    }

    fn named(&'static self, name: &str) -> Option<Found> {
        if let Some(index) = self.by_name.get(name) {
            let emoji = &self.emojis[*index];
            return Some((emoji.in_tone(0)?, Some(emoji)));
        }
        let emoji = self.aliases.get(name)?;
        let index = self.by_emoji.get(&without_variation(emoji));
        Some((emoji, index.map(|index| &self.emojis[*index])))
    }

    fn find(&'static self, name: &str) -> Option<Found> {
        let name = normal(name);
        self.named(&name).or_else(|| {
            let (base, tone) = split_tone(&name)?;
            // The names that are exceptions to the rule are in the table.
            if let Some(emoji) = self.aliases.get(format!("{base}_tone{tone}").as_str()) {
                return Some((emoji, None));
            }
            let (_, emoji) = self.named(base)?;
            Some((emoji?.in_tone(tone)?, None))
        })
    }
}

/// An emoji, and what it is in the picker if it can still take a skin tone.
type Found = (&'static str, Option<&'static Emoji>);

fn normal(name: &str) -> Cow<'static, str> {
    Cow::Owned(name.replace('-', "_"))
}

fn without_variation(emoji: &str) -> String {
    emoji.replace(VARIATION, "")
}

/// Reads `name_tone3` and `name_medium_skin_tone`.
fn split_tone(name: &str) -> Option<(&str, usize)> {
    if let Some(rest) = name.strip_suffix("_skin_tone") {
        // `medium_light` ends in `light` too: the longest is meant.
        return TONES
            .iter()
            .enumerate()
            .filter_map(|(index, tone)| {
                let base = rest.strip_suffix(tone)?.strip_suffix('_')?;
                Some((base, index + 1))
            })
            .min_by_key(|(base, _)| base.len())
            .filter(|(base, _)| !base.is_empty());
    }
    let (base, tone) = name.rsplit_once("_tone")?;
    let tone = tone.parse().ok()?;
    ((1..=5).contains(&tone) && !base.is_empty()).then_some((base, tone))
}

/// `text` with its names of emojis replaced.
pub(crate) fn with_emojis(text: &str) -> Cow<'_, str> {
    replace(text, &[])
}

/// The same for Markdown that is shown as it was written: not in code, and not where a
/// colon was escaped.
pub(crate) fn with_emojis_in_source(source: &str) -> String {
    let mut shown = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(start) = rest.find('`') {
        let (before, code) = rest.split_at(start);
        let length = veyvox_domain::mentions::code_length(code).unwrap_or(1);
        shown.push_str(&replace(before, &escaped_colons(before)));
        shown.push_str(&code[..length]);
        rest = &code[length..];
    }
    shown.push_str(&replace(rest, &escaped_colons(rest)));
    shown
}

/// `text` with its names of emojis replaced, where the colons at `literal` are only colons.
pub(crate) fn replace<'a>(text: &'a str, literal: &[usize]) -> Cow<'a, str> {
    if !text.contains(':') {
        return Cow::Borrowed(text);
    }
    let addresses = addresses(text);
    let mut shown = String::new();
    let mut copied = 0;
    let mut from = 0;
    while let Some(start) = text[from..].find(':').map(|at| from + at) {
        let Some(close) = name_end(text, start) else {
            from = start + 1;
            continue;
        };
        if let Some(address) = addresses
            .iter()
            .find(|it| it.start <= close && start < it.end)
        {
            from = address.end.max(close);
            continue;
        }
        let is_colon = |at: &usize| !literal.contains(at);
        let found = [start, close]
            .iter()
            .all(is_colon)
            .then(|| read(text, start, close, is_colon))
            .flatten();
        match found {
            Some((emoji, end)) => {
                shown.push_str(&text[copied..start]);
                shown.push_str(emoji);
                copied = end;
                from = end;
            }
            // Its second colon can be the first one of the next name.
            None => from = close,
        }
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    shown.push_str(&text[copied..]);
    Cow::Owned(shown)
}

/// Reads the name between two colons and where it ends, with its skin tone if there is one.
fn read(
    text: &str,
    start: usize,
    close: usize,
    is_colon: impl Fn(&usize) -> bool,
) -> Option<(&'static str, usize)> {
    let is_free = |character: Option<char>| !character.is_some_and(|it| it.is_ascii_alphanumeric());
    if !is_free(text[..start].chars().next_back()) {
        return None;
    }
    let end = close + 1;
    let tone = picker_tone(&text[end..]).filter(|(_, length)| {
        is_colon(&end)
            && is_colon(&(end + length - 1))
            && is_free(text[end + length..].chars().next())
    });
    if tone.is_none() && !is_free(text[end..].chars().next()) {
        return None;
    }

    let (emoji, picked) = TABLE.find(&text[start + 1..close])?;
    let toned = tone.and_then(|(tone, length)| Some((picked?.in_tone(tone)?, end + length)));
    Some(toned.unwrap_or((emoji, end)))
}

/// Where the name ends that starts after the colon at `start`.
fn name_end(text: &str, start: usize) -> Option<usize> {
    let name = &text[start + 1..];
    let is_name = |byte: u8| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'+' | b'-')
    };
    let length = name.bytes().take_while(|byte| is_name(*byte)).count();
    (length > 0 && name.as_bytes().get(length) == Some(&b':')).then_some(start + 1 + length)
}

/// Reads `:skin-tone-3:`, the way the picker writes it, where 1 is no skin tone. Returns
/// how long that is.
fn picker_tone(text: &str) -> Option<(usize, usize)> {
    const START: &str = ":skin-tone-";
    let tone = text.strip_prefix(START)?;
    let digit = tone
        .bytes()
        .next()
        .filter(|it| (b'1'..=b'6').contains(it))?;
    (tone.as_bytes().get(1) == Some(&b':')).then_some((usize::from(digit - b'1'), START.len() + 2))
}

/// Where addresses are written, in which nothing is a name.
fn addresses(text: &str) -> Vec<Range<usize>> {
    let ends = |character: char| character.is_whitespace() || matches!(character, '<' | '>');
    let mut found = Vec::new();
    let mut at = 0;
    for word in text.split_inclusive(ends) {
        let bare = word.trim_end_matches(ends);
        let scheme = bare.find("://").and_then(|colon| {
            let is_scheme = |it: char| it.is_ascii_alphanumeric() || matches!(it, '+' | '.' | '-');
            let before = &bare[..colon];
            let start = before.trim_end_matches(is_scheme).len();
            let scheme = &before[start..];
            let letter = scheme.find(|it: char| it.is_ascii_alphabetic())?;
            Some(start + letter)
        });
        let lower = bare.to_ascii_lowercase();
        let www = lower.find("www.").filter(|start| {
            !lower[..*start].ends_with(|it: char| it.is_alphanumeric() || it == '_')
        });
        if let Some(start) = [scheme, www].into_iter().flatten().min() {
            found.push(at + start..at + bare.len());
        }
        at += word.len();
    }
    found
}

/// Where colons are written as `\:`.
fn escaped_colons(text: &str) -> Vec<usize> {
    let colons = text.match_indices(':').map(|(at, _)| at);
    colons
        .filter(|at| {
            let before = &text[..*at];
            (before.len() - before.trim_end_matches('\\').len()) % 2 == 1
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::the_name_of_the_picker("hi :wave:!", "hi 👋!")]
    #[case::another_name_of_it(":thumbsup:", "👍")]
    #[case::two_in_a_row(":wave::wave:", "👋👋")]
    #[case::a_dash_is_a_line(":flag_br: :flag-br:", "🇧🇷 🇧🇷")]
    #[case::a_name_of_discord(":cross:", "✝️")]
    #[case::a_tone_of_the_picker(":wave::skin-tone-4:", "👋🏽")]
    #[case::a_tone_of_discord(":wave_tone1: :wave_medium_light_skin_tone:", "👋🏻 👋🏼")]
    #[case::one_that_has_no_tones(":grinning::skin-tone-4:", "😀:skin-tone-4:")]
    #[case::no_name(":nobody:", ":nobody:")]
    #[case::after_no_name(":nobody::wave:", ":nobody:👋")]
    #[case::in_a_word("user:wave:42 a:wave: :wave:b", "user:wave:42 a:wave: :wave:b")]
    #[case::in_an_address("https://example.com/:wave: :wave:", "https://example.com/:wave: 👋")]
    #[case::in_an_address_without_scheme("(www.example.com/:wave:", "(www.example.com/:wave:")]
    #[case::next_to_other_scripts("é:wave:是", "é👋是")]
    fn a_name_becomes_its_emoji(#[case] text: &str, #[case] shown: &str) {
        assert_eq!(with_emojis(text), shown);
    }

    #[test]
    fn a_name_in_code_or_with_an_escaped_colon_stays() {
        let source = r"`:wave:` \:wave: :wave: ```:wave:``` \\:wave: `:wave:";
        let shown = r"`:wave:` \:wave: 👋 ```:wave:``` \\👋 `👋";
        assert_eq!(with_emojis_in_source(source), shown);
    }

    #[test]
    fn every_line_of_the_table_is_an_emoji() {
        assert!(TABLE.emojis.len() > 1800);
        assert!(TABLE.aliases.len() > 700);
        for emoji in &TABLE.emojis {
            assert!(matches!(emoji.skins.len(), 1 | 6), "{emoji:?}");
        }
        for (kind, name) in KINDS.iter().enumerate() {
            assert!(of_kind(kind).count() > 50, "{name}");
        }
    }

    #[test]
    fn a_search_finds_what_all_words_are_about() {
        let names = |words| -> Vec<_> { search(words, 90).iter().map(|it| it.name).collect() };

        assert_eq!(names("wave")[0], "wave");
        assert_eq!(names(" CAT  face ")[0], "cat");
        assert!(names("br").contains(&"flag-br"));
        assert_eq!(names("👋"), ["wave"]);
        assert_eq!(names("nothingofthat"), [""; 0]);
        assert_eq!(names(" "), [""; 0]);
        assert_eq!(search("a", 90).len(), 90);
    }

    #[test]
    fn an_emoji_without_skin_tones_stays_as_it_is() {
        assert_eq!(by_name("wave").unwrap().toned(3), "👋🏽");
        assert_eq!(by_name("grinning").unwrap().toned(3), "😀");
    }
}
