//! Dates, numbers and lists as each language writes them. `formats.json` has what a
//! browser does, so that every client writes them the same.

use std::collections::BTreeMap;

use jiff::{Timestamp, Unit, civil::Date, tz::TimeZone};
use serde::Deserialize;

use crate::{Language, plural::Plural};

/// What the calendar of Thailand is ahead.
const BUDDHIST_ERA: i16 = 543;
const MINUTE_MS: i64 = 60 * 1000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;
/// From the largest, with a month of 30 and a year of 365 days.
const SPANS: [(&str, i64); 6] = [
    ("year", 365 * DAY_MS),
    ("month", 30 * DAY_MS),
    ("week", 7 * DAY_MS),
    ("day", DAY_MS),
    ("hour", HOUR_MS),
    ("minute", MINUTE_MS),
];

/// How to write a point in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DateStyle {
    /// `2:05 PM`
    Time,
    /// `Mar 15`
    DayMonth,
    /// `Dec 14, 2025`
    DayMonthYear,
    /// `March 15, 2026`
    Long,
    /// `Mar 15, 2026`, always with the year.
    Medium,
    /// `3/15/2026`
    Numeric,
    /// `Sunday, March 15, 2026`
    Full,
    /// `Mar 15, 2026, 2:05 PM`
    DateTime,
}

/// How a language writes values, in the time zone of the reader. Points in time are
/// milliseconds since 1970, as on the wire.
#[derive(Debug, Clone)]
pub struct Formats {
    language: Language,
    zone: TimeZone,
    rules: Rules,
}

/// What `formats.json` has of a language.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Rules {
    dates: BTreeMap<DateStyle, DateRule>,
    relative: BTreeMap<String, RelativeRule>,
    number: NumberRule,
    bytes: Vec<Forms>,
    millisecond: Forms,
    list: ListRule,
}

/// A pattern for each plural form, such as `one`.
type Forms = BTreeMap<String, String>;

#[derive(Debug, Clone, Deserialize)]
struct DateRule {
    pattern: String,
    #[serde(default)]
    months: Vec<String>,
    /// From Sunday.
    #[serde(default)]
    weekdays: Vec<String>,
    /// Before and after noon.
    #[serde(default)]
    halves: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RelativeRule {
    /// Such as "yesterday" for -1.
    words: BTreeMap<String, String>,
    past: Forms,
    future: Forms,
}

#[derive(Debug, Clone, Deserialize)]
struct NumberRule {
    decimal: String,
    group: String,
    /// How many digits a group has after the first.
    secondary: usize,
    /// How many digits a number needs to have groups.
    smallest: usize,
    percent: String,
}

#[derive(Debug, Clone, Deserialize)]
struct ListRule {
    two: String,
    first: String,
    middle: String,
    last: String,
}

impl Formats {
    pub(crate) const fn new(language: Language, zone: TimeZone, rules: Rules) -> Self {
        Self {
            language,
            zone,
            rules,
        }
    }

    pub(crate) fn in_zone(self, zone: TimeZone) -> Self {
        Self { zone, ..self }
    }

    /// A point in time.
    #[must_use]
    pub fn date(&self, at_ms: i64, style: DateStyle) -> String {
        let (Ok(at), Some(rule)) = (
            Timestamp::from_millisecond(at_ms),
            self.rules.dates.get(&style),
        ) else {
            return String::new();
        };
        let at = at.to_zoned_datetime(self.zone.clone());
        let hour = at.hour();
        let half_hour = if hour % 12 == 0 { 12 } else { hour % 12 };
        let name = |names: &[String], index: i8| {
            let index = usize::try_from(index).unwrap_or_default();
            names.get(index).cloned().unwrap_or_default()
        };
        fill(&rule.pattern, |field| {
            Some(match field {
                "d" => at.day().to_string(),
                "dd" => format!("{:02}", at.day()),
                "M" => at.month().to_string(),
                "MM" => format!("{:02}", at.month()),
                "month" => name(&rule.months, at.month() - 1),
                "y" => at.year().to_string(),
                "buddhist" => (at.year() + BUDDHIST_ERA).to_string(),
                "weekday" => name(&rule.weekdays, at.weekday().to_sunday_zero_offset()),
                "H" => hour.to_string(),
                "HH" => format!("{hour:02}"),
                "h" => half_hour.to_string(),
                "hh" => format!("{half_hour:02}"),
                "mm" => format!("{:02}", at.minute()),
                "half" => name(&rule.halves, hour / 12),
                _ => return None,
            })
        })
    }

    /// `Mar 15` in this year, `Dec 14, 2025` in another.
    #[must_use]
    pub fn short_date(&self, at_ms: i64, now_ms: i64) -> String {
        let year = |at| self.day(at).map(Date::year);
        let style = if year(at_ms) == year(now_ms) {
            DateStyle::DayMonth
        } else {
            DateStyle::DayMonthYear
        };
        self.date(at_ms, style)
    }

    /// `5 minutes ago`, `in 3 days`: in the largest unit that fits.
    #[must_use]
    pub fn relative_time(&self, at_ms: i64, now_ms: i64) -> String {
        let distance = at_ms.saturating_sub(now_ms);
        let fits = SPANS
            .iter()
            .find(|(_, length)| distance.unsigned_abs() >= length.unsigned_abs());
        match fits {
            Some((unit, length)) => {
                // Half a unit more in the past is still the later one, as in a browser.
                let units = (2 * distance + length).div_euclid(2 * length);
                self.relative(units, unit)
            }
            None => self.relative(0, "second"),
        }
    }

    /// `today`, `3 days ago`: by the calendar, so 11 pm and 1 am are a day apart.
    #[must_use]
    pub fn relative_day(&self, at_ms: i64, now_ms: i64) -> String {
        self.relative(self.days_until(at_ms, now_ms), "day")
    }

    /// How many days the calendar turns from now until then.
    #[must_use]
    pub fn days_until(&self, at_ms: i64, now_ms: i64) -> i64 {
        let (Some(day), Some(today)) = (self.day(at_ms), self.day(now_ms)) else {
            return 0;
        };
        today
            .until((Unit::Day, day))
            .map_or(0, |span| i64::from(span.get_days()))
    }

    /// `1,234,567`
    #[must_use]
    pub fn number(&self, value: u64) -> String {
        self.grouped(&value.to_string())
    }

    /// `12.5`: with one decimal, unless it is whole.
    #[must_use]
    pub fn tenths(&self, value: f64) -> String {
        let text = format!("{:.1}", value.max(0.0));
        let (whole, tenth) = text.split_once('.').unwrap_or((&text, "0"));
        self.with_tenth(whole, tenth)
    }

    /// `12.25`: with up to two decimals.
    #[must_use]
    pub fn hundredths(&self, value: f64) -> String {
        let text = format!("{:.2}", value.max(0.0));
        let (whole, rest) = text.split_once('.').unwrap_or((&text, ""));
        match rest.trim_end_matches('0') {
            "" => self.grouped(whole),
            rest => self.with_tenth(whole, rest),
        }
    }

    /// `150%` for 150.
    #[must_use]
    pub fn percent(&self, percent: u64) -> String {
        with_number(&self.rules.number.percent, &self.number(percent))
    }

    /// `1.5 kB`, in steps of 1024.
    #[must_use]
    pub fn bytes(&self, bytes: u64) -> String {
        let mut index = 0;
        let mut unit = 1_u128;
        while u128::from(bytes) >= unit * 1024 && index + 1 < self.rules.bytes.len() {
            unit *= 1024;
            index += 1;
        }
        // In tenths, because no unit is written with more than one decimal.
        let tenths = (u128::from(bytes) * 20 + unit) / (unit * 2);
        let (whole, tenth) = (tenths / 10, tenths % 10);
        let forms = self.rules.bytes.get(index);
        let pattern = if tenth == 0 {
            self.form(forms, u64::try_from(whole).unwrap_or(u64::MAX))
        } else {
            let pattern = forms.and_then(|forms| forms.get("fraction"));
            pattern.map_or("{n}", String::as_str)
        };
        with_number(
            pattern,
            &self.with_tenth(&whole.to_string(), &tenth.to_string()),
        )
    }

    /// `250 ms`
    #[must_use]
    pub fn milliseconds(&self, value: u64) -> String {
        let pattern = self.form(Some(&self.rules.millisecond), value);
        with_number(pattern, &self.number(value))
    }

    /// `05:08` or `2:05:08`
    #[must_use]
    pub fn duration(seconds: u64) -> String {
        let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        if hours == 0 {
            format!("{minutes:02}:{seconds:02}")
        } else {
            format!("{hours}:{minutes:02}:{seconds:02}")
        }
    }

    /// `You, Mira, and 3 others`
    #[must_use]
    pub fn list<Item: AsRef<str>>(&self, items: &[Item]) -> String {
        let rule = &self.rules.list;
        let mut list = String::new();
        for (index, item) in items.iter().enumerate() {
            list.push_str(match (index, items.len() - index) {
                (0, _) => "",
                (1, 1) => &rule.two,
                (_, 1) => &rule.last,
                (1, _) => &rule.first,
                _ => &rule.middle,
            });
            list.push_str(item.as_ref());
        }
        list
    }

    fn day(&self, at_ms: i64) -> Option<Date> {
        let at = Timestamp::from_millisecond(at_ms).ok()?;
        Some(at.to_zoned_datetime(self.zone.clone()).date())
    }

    fn relative(&self, count: i64, unit: &str) -> String {
        let Some(rule) = self.rules.relative.get(unit) else {
            return String::new();
        };
        if let Some(word) = rule.words.get(&count.to_string()) {
            return word.clone();
        }
        let forms = if count < 0 { &rule.past } else { &rule.future };
        let count = count.unsigned_abs();
        with_number(self.form(Some(forms), count), &self.number(count))
    }

    fn form<'a>(&self, forms: Option<&'a Forms>, count: u64) -> &'a str {
        let form = Plural::of(self.language, count).suffix();
        forms
            .and_then(|forms| forms.get(form).or_else(|| forms.get("other")))
            .map_or("{n}", String::as_str)
    }

    fn with_tenth(&self, whole: &str, tenth: &str) -> String {
        let whole = self.grouped(whole);
        if tenth == "0" {
            whole
        } else {
            format!("{whole}{}{tenth}", self.rules.number.decimal)
        }
    }

    fn grouped(&self, digits: &str) -> String {
        let rule = &self.rules.number;
        if digits.len() < rule.smallest {
            return digits.to_owned();
        }
        let mut grouped = String::with_capacity(digits.len() * 2);
        for (index, digit) in digits.chars().enumerate() {
            let rest = digits.len() - index;
            let starts_group = rest == 3 || (rest > 3 && (rest - 3).is_multiple_of(rule.secondary));
            if index > 0 && starts_group {
                grouped.push_str(&rule.group);
            }
            grouped.push(digit);
        }
        grouped
    }
}

/// Puts values in the place of `{names}`.
fn fill(pattern: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut filled = String::new();
    let mut rest = pattern;
    while let Some((before, after)) = rest.split_once('{') {
        filled.push_str(before);
        let (name, after) = after.split_once('}').unwrap_or((after, ""));
        filled.push_str(&value(name).unwrap_or_default());
        rest = after;
    }
    filled + rest
}

fn with_number(pattern: &str, number: &str) -> String {
    pattern.replace("{n}", number)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::Catalog;

    const NOW: i64 = 1_800_000_000_000;

    /// Runs `check` with what a browser answered in each language.
    fn compare(kind: &str, check: impl Fn(&Formats, &Value, &str) -> Vec<String>) {
        let answers: BTreeMap<String, Value> =
            serde_json::from_str(include_str!("../tests/fixtures/formats.json")).unwrap();
        assert_eq!(answers.len(), Language::ALL.len());
        let wrong: Vec<String> = answers
            .iter()
            .flat_map(|(code, answers)| {
                let catalog =
                    Catalog::load(Language::from_tag(code).unwrap()).with_zone(TimeZone::UTC);
                check(catalog.formats(), &answers[kind], code)
            })
            .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The pairs of a value and its text of which ours is another.
    fn differing(code: &str, pairs: &Value, ours: impl Fn(&Value) -> String) -> Vec<String> {
        let pairs = pairs.as_array().unwrap().iter();
        pairs
            .filter(|pair| ours(&pair[0]) != pair[1].as_str().unwrap())
            .map(|pair| format!("{code}: {:?} for {pair}", ours(&pair[0])))
            .collect()
    }

    #[test]
    fn dates_are_written_as_in_a_browser() {
        compare("dates", |formats, styles, code| {
            let styles = styles.as_object().unwrap().iter();
            styles
                .flat_map(|(style, pairs)| {
                    let style = serde_json::from_value(style.as_str().into()).unwrap();
                    differing(code, pairs, |at| formats.date(at.as_i64().unwrap(), style))
                })
                .collect()
        });
    }

    #[test]
    fn numbers_are_written_as_in_a_browser() {
        compare("numbers", |formats, pairs, code| {
            differing(code, pairs, |value| formats.number(value.as_u64().unwrap()))
        });
        compare("percents", |formats, pairs, code| {
            differing(code, pairs, |value| {
                formats.percent(value.as_u64().unwrap())
            })
        });
        compare("milliseconds", |formats, pairs, code| {
            differing(code, pairs, |value| {
                formats.milliseconds(value.as_u64().unwrap())
            })
        });
    }

    #[test]
    fn a_number_has_a_decimal_only_if_it_is_not_whole() {
        let catalog = |tag| Catalog::load(Language::from_tag(tag).unwrap());
        let english = catalog("en");
        let german = catalog("de");

        assert_eq!(english.formats().tenths(90.0), "90");
        assert_eq!(english.formats().tenths(71.25), "71.2");
        assert_eq!(english.formats().tenths(89.96), "90");
        assert_eq!(german.formats().tenths(1234.5), "1.234,5");
    }

    #[test]
    fn sizes_are_written_as_in_a_browser() {
        compare("bytes", |formats, pairs, code| {
            differing(code, pairs, |value| formats.bytes(value.as_u64().unwrap()))
        });
    }

    #[test]
    fn distances_in_time_are_written_as_in_a_browser() {
        compare("relative", |formats, units, code| {
            let units = units.as_object().unwrap().iter();
            units
                .flat_map(|(unit, pairs)| {
                    differing(code, pairs, |count| {
                        formats.relative(count.as_i64().unwrap(), unit)
                    })
                })
                .collect()
        });
    }

    #[test]
    fn lists_are_written_as_in_a_browser() {
        compare("lists", |formats, pairs, code| {
            differing(code, pairs, |items| {
                let items: Vec<String> = serde_json::from_value(items.clone()).unwrap();
                formats.list(&items)
            })
        });
    }

    #[test]
    fn time_goes_by_in_the_largest_unit_that_fits() {
        let catalog = Catalog::load(Language::En);
        let ago = |ms: i64| catalog.formats().relative_time(NOW - ms, NOW);
        assert_eq!(ago(0), "now");
        assert_eq!(ago(MINUTE_MS - 1), "now");
        assert_eq!(ago(5 * MINUTE_MS), "5 minutes ago");
        assert_eq!(ago(DAY_MS), "yesterday");
        assert_eq!(ago(-3 * HOUR_MS), "in 3 hours");
        assert_eq!(ago(400 * DAY_MS), "last year");
    }

    #[test]
    fn a_day_ends_at_midnight_where_the_reader_is() {
        let zone = TimeZone::fixed(jiff::tz::offset(-3));
        let catalog = Catalog::load(Language::En).with_zone(zone);
        let midnight = 1_800_068_400_000; // 16 January 2027, 00:00 at UTC-3
        let day = |at| catalog.formats().relative_day(at, midnight);
        assert_eq!(day(midnight), "today");
        assert_eq!(day(midnight - 1), "yesterday");
    }

    #[test]
    fn another_year_is_written_out() {
        let catalog = Catalog::load(Language::En).with_zone(TimeZone::UTC);
        let formats = catalog.formats();
        assert_eq!(formats.short_date(NOW, NOW), "Jan 15");
        assert_eq!(formats.short_date(NOW - 30 * DAY_MS, NOW), "Dec 16, 2026");
    }

    #[test]
    fn a_number_has_a_decimal_only_when_it_needs_one() {
        let texts = crate::Catalog::load(Language::Pt);
        assert_eq!(texts.formats().tenths(1.5), "1,5");
        assert_eq!(texts.formats().tenths(2.0), "2");
    }

    #[test]
    fn a_duration_has_hours_only_when_it_needs_them() {
        assert_eq!(Formats::duration(308), "05:08");
        assert_eq!(Formats::duration(7508), "2:05:08");
    }
}
