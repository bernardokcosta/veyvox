//! The languages there are, and which one somebody gets.

/// Declares the languages in the order a list of them has.
macro_rules! languages {
    ($($language:ident $code:literal $name:literal,)*) => {
        /// A language the clients speak.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[expect(missing_docs, reason = "their codes")]
        pub enum Language {
            $($language,)*
        }

        impl Language {
            /// All of them, in the order of a list to choose from.
            pub const ALL: &[Self] = &[$(Self::$language,)*];

            /// `en`
            #[must_use]
            pub const fn code(self) -> &'static str {
                match self {
                    $(Self::$language => $code,)*
                }
            }

            /// What its speakers call it.
            #[must_use]
            pub const fn native_name(self) -> &'static str {
                match self {
                    $(Self::$language => $name,)*
                }
            }

            /// A page loads its language, instead of all of them.
            #[cfg(not(target_arch = "wasm32"))]
            pub(crate) const fn packed(self) -> &'static [u8] {
                match self {
                    $(Self::$language => {
                        include_bytes!(concat!(env!("OUT_DIR"), "/", $code))
                    })*
                }
            }
        }
    };
}

languages! {
    En "en" "English",
    Ru "ru" "Русский",
    De "de" "Deutsch",
    Pt "pt" "Português (Brasil)",
    Zh "zh" "简体中文",
    Es "es" "Español",
    Fr "fr" "Français",
    It "it" "Italiano",
    Uk "uk" "Українська",
    Pl "pl" "Polski",
    Nl "nl" "Nederlands",
    Sv "sv" "Svenska",
    Da "da" "Dansk",
    Nb "nb" "Norsk (bokmål)",
    Fi "fi" "Suomi",
    Cs "cs" "Čeština",
    Ro "ro" "Română",
    Tr "tr" "Türkçe",
    Ar "ar" "العربية",
    Hi "hi" "हिन्दी",
    Id "id" "Bahasa Indonesia",
    Vi "vi" "Tiếng Việt",
    Th "th" "ไทย",
    Ja "ja" "日本語",
    Ko "ko" "한국어",
}

impl Language {
    /// Whether it is written from right to left.
    #[must_use]
    pub const fn is_rtl(self) -> bool {
        matches!(self, Self::Ar)
    }

    /// The language of a tag such as `de-CH`. Regions are not told apart: a reader of
    /// Swiss German gets German.
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        let base = tag.trim().split(['-', '_']).next()?.to_ascii_lowercase();
        let code = if base == "no" { "nb" } else { &base };
        Self::ALL
            .iter()
            .copied()
            .find(|language| language.code() == code)
    }

    /// The first of somebody's languages there is, or English.
    #[must_use]
    pub fn best_of<Tag: AsRef<str>>(tags: impl IntoIterator<Item = Tag>) -> Self {
        tags.into_iter()
            .find_map(|tag| Self::from_tag(tag.as_ref()))
            .unwrap_or(Self::En)
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("de-CH", Some(Language::De))]
    #[case("pt_PT.UTF-8", Some(Language::Pt))]
    #[case("ZH-Hant-TW", Some(Language::Zh))]
    #[case("no", Some(Language::Nb))]
    #[case("xx", None)]
    #[case("", None)]
    fn a_tag_names_a_language(#[case] tag: &str, #[case] expected: Option<Language>) {
        assert_eq!(Language::from_tag(tag), expected);
    }

    #[test]
    fn the_order_of_the_reader_decides() {
        assert_eq!(Language::best_of(["xx", "fr-CA", "de"]), Language::Fr);
        assert_eq!(Language::best_of(["xx"]), Language::En);
    }
}
