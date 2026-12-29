//! The texts of the clients in every language, with their plurals.
//!
//! A program carries all of them. In a page there are none: it loads the files that
//! [`Catalog::file`] gives to whoever makes the page.
//!
//! ```
//! use veyvox_locale::{Catalog, Language};
//!
//! let texts = Catalog::load(Language::Pt);
//! assert_eq!(texts.get("common:actions.cancel"), "Cancelar");
//! ```

mod formats;
mod language;
mod plural;
mod template;

#[cfg(not(target_arch = "wasm32"))]
use std::io::Read as _;
use std::{collections::HashMap, fmt::Display};

#[cfg(not(target_arch = "wasm32"))]
use flate2::read::DeflateDecoder;

pub use jiff::tz::TimeZone;
use serde::Deserialize;

use crate::{formats::Rules, plural::Plural, template::Template};
pub use crate::{
    formats::{DateStyle, Formats},
    language::Language,
    template::Piece,
};

/// The value a placeholder such as `{{name}}` stands for.
pub type Value<'a> = (&'a str, &'a dyn Display);

/// All texts in one language. What it does not have is in English.
#[derive(Debug)]
pub struct Catalog {
    language: Language,
    formats: Formats,
    texts: HashMap<String, String>,
    english: Option<HashMap<String, String>>,
}

impl Catalog {
    /// Unpacks a language, which takes a few milliseconds.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn load(language: Language) -> Self {
        let english = (language != Language::En).then(|| unpack(Language::En));
        Self::new(language, unpack(language), english)
    }

    /// Everything about a language in one file.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn file(language: Language) -> String {
        let mut file = String::new();
        match DeflateDecoder::new(language.packed()).read_to_string(&mut file) {
            Ok(_) => file,
            Err(error) => unreachable!("the build packed {language:?}: {error}"),
        }
    }

    /// Reads the [`file`](Self::file) of a language, and that of English for what it lacks.
    ///
    /// # Errors
    ///
    /// If one of them is something else.
    pub fn read(language: Language, own: &str, english: &str) -> Result<Self, serde_json::Error> {
        let of_others = if language == Language::En {
            None
        } else {
            Some(serde_json::from_str(english)?)
        };
        Ok(Self::new(language, serde_json::from_str(own)?, of_others))
    }

    fn new(language: Language, own: Packed, english: Option<Packed>) -> Self {
        Self {
            language,
            formats: Formats::new(language, TimeZone::system(), own.formats),
            texts: own.texts,
            english: english.map(|it| it.texts),
        }
    }

    /// The same for readers in another time zone than that of the device.
    #[must_use]
    pub fn with_zone(mut self, zone: TimeZone) -> Self {
        self.formats = self.formats.in_zone(zone);
        self
    }

    /// How it writes dates and numbers.
    #[must_use]
    pub const fn formats(&self) -> &Formats {
        &self.formats
    }

    /// The language it is in.
    #[must_use]
    pub const fn language(&self) -> Language {
        self.language
    }

    /// A text without values, such as `auth:login.title`. A key that does not exist is its
    /// own text; a test makes sure there is none in the clients.
    #[must_use]
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        self.find(key).unwrap_or(key)
    }

    /// Whether there is a text, for keys that come from outside such as error codes.
    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        self.find(key).is_some()
    }

    /// A text with values.
    #[must_use]
    pub fn fill(&self, key: &str, values: &[Value<'_>]) -> String {
        Template::new(self.get(key)).fill(values)
    }

    /// A text about a number of things. Its placeholder is `{{count}}`.
    #[must_use]
    pub fn count(&self, key: &str, count: u64, values: &[Value<'_>]) -> String {
        let mut all: Vec<Value<'_>> = vec![("count", &count)];
        all.extend_from_slice(values);
        Template::new(self.find_for(key, count).unwrap_or(key)).fill(&all)
    }

    /// A text of which parts are shown in a way of their own, such as a link. Tags in a
    /// value are text.
    #[must_use]
    pub fn pieces(&self, key: &str, values: &[Value<'_>]) -> Vec<Piece> {
        Template::new(self.get(key)).pieces(values)
    }

    fn find(&self, key: &str) -> Option<&str> {
        self.texts
            .get(key)
            .or_else(|| self.english.as_ref()?.get(key))
            .map(String::as_str)
    }

    fn find_for(&self, key: &str, count: u64) -> Option<&str> {
        let forms = |language, texts: &'_ HashMap<String, String>| {
            // "Nobody" instead of "0 people", where a language has it.
            let zero = (count == 0).then_some(Plural::Zero);
            zero.into_iter()
                .chain([Plural::of(language, count), Plural::Other])
                .map(|form| format!("{key}_{}", form.suffix()))
                .chain([key.to_owned()])
                .find(|key| texts.contains_key(key))
        };
        let of = |language, texts| {
            let key = forms(language, texts)?;
            texts.get(&key).map(String::as_str)
        };
        of(self.language, &self.texts).or_else(|| of(Language::En, self.english.as_ref()?))
    }
}

/// What the build put into a file.
#[derive(Deserialize)]
struct Packed {
    texts: HashMap<String, String>,
    formats: Rules,
}

#[cfg(not(target_arch = "wasm32"))]
fn unpack(language: Language) -> Packed {
    match serde_json::from_reader(DeflateDecoder::new(language.packed())) {
        Ok(packed) => packed,
        Err(error) => unreachable!("the build packed {language:?}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn every_language_has_texts_of_its_own() {
        for language in Language::ALL {
            let catalog = Catalog::load(*language);
            assert!(
                catalog.texts.contains_key("auth:login.title"),
                "{language:?}"
            );
        }
    }

    #[test]
    fn a_page_reads_the_same_from_files() {
        let english = Catalog::file(Language::En);
        let read = Catalog::read(Language::Pt, &Catalog::file(Language::Pt), &english).unwrap();

        assert_eq!(read.texts, Catalog::load(Language::Pt).texts);
        assert_eq!(read.english, Catalog::load(Language::Pt).english);
        assert!(Catalog::read(Language::Pt, "<!DOCTYPE html>", &english).is_err());
    }

    #[test]
    fn a_text_that_is_missing_is_in_english() {
        let mut catalog = Catalog::load(Language::De);
        catalog.texts.remove("auth:login.title");
        assert_eq!(
            catalog.get("auth:login.title"),
            Catalog::load(Language::En).get("auth:login.title")
        );
    }

    #[test]
    fn an_unknown_key_is_shown_as_it_is() {
        let catalog = Catalog::load(Language::En);
        assert_eq!(catalog.get("auth:no.such"), "auth:no.such");
        assert!(!catalog.has("auth:no.such"));
    }

    fn catalog(language: Language, texts: &[(&str, &str)]) -> Catalog {
        let own = |(key, text): &(&str, &str)| ((*key).to_owned(), (*text).to_owned());
        Catalog {
            language,
            formats: Catalog::load(language).formats,
            texts: texts.iter().map(own).collect(),
            english: None,
        }
    }

    #[rstest]
    #[case(0, "nobody")]
    #[case(1, "1 one")]
    #[case(3, "3 few")]
    #[case(5, "5 many")]
    #[case(21, "21 one")]
    fn a_number_chooses_its_form(#[case] count: u64, #[case] expected: &str) {
        let russian = catalog(
            Language::Ru,
            &[
                ("x:n_zero", "nobody"),
                ("x:n_one", "{{count}} one"),
                ("x:n_few", "{{count}} few"),
                ("x:n_many", "{{count}} many"),
                ("x:n_other", "{{count}} other"),
            ],
        );
        assert_eq!(russian.count("x:n", count, &[]), expected);
    }

    #[test]
    fn a_form_a_language_lacks_is_the_general_one() {
        let polish = catalog(Language::Pl, &[("x:n_other", "{{count}} by {{name}}")]);
        assert_eq!(polish.count("x:n", 3, &[("name", &"alice")]), "3 by alice");
    }
}
