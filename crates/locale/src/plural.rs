//! Which form of a text a number takes. The rules are those of the Unicode CLDR for whole
//! numbers; `tests/fixtures/plurals.json` has what a browser answers.

use crate::Language;

/// Languages that count millions apart: "un millón de".
const MILLION: u64 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plural {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

impl Plural {
    pub(crate) const fn suffix(self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::One => "one",
            Self::Two => "two",
            Self::Few => "few",
            Self::Many => "many",
            Self::Other => "other",
        }
    }

    pub(crate) const fn of(language: Language, count: u64) -> Self {
        use Language::{
            Ar, Cs, Da, De, En, Es, Fi, Fr, Hi, Id, It, Ja, Ko, Nb, Nl, Pl, Pt, Ro, Ru, Sv, Th, Tr,
            Uk, Vi, Zh,
        };
        let is_millions = count != 0 && count.is_multiple_of(MILLION);
        match (language, count) {
            (Id | Ja | Ko | Th | Vi | Zh, _) => Self::Other,
            (Fr | Hi | Pt, 0) | (_, 1) => Self::One,
            (Ru | Uk, _) => match (count % 10, count % 100) {
                (1, tens) if tens != 11 => Self::One,
                (2..=4, tens) if !matches!(tens, 12..=14) => Self::Few,
                _ => Self::Many,
            },
            (Ar, 0) => Self::Zero,
            (Ar, 2) => Self::Two,
            (Ar, _) => match count % 100 {
                3..=10 => Self::Few,
                11..=99 => Self::Many,
                _ => Self::Other,
            },
            (Cs, 2..=4) => Self::Few,
            (Pl, _) => match (count % 10, count % 100) {
                (2..=4, tens) if !matches!(tens, 12..=14) => Self::Few,
                _ => Self::Many,
            },
            (Ro, _) if count == 0 || matches!(count % 100, 1..=19) => Self::Few,
            (Es | Fr | It | Pt, _) if is_millions => Self::Many,
            (Cs | Da | De | En | Es | Fi | Fr | Hi | It | Nb | Nl | Pt | Ro | Sv | Tr, _) => {
                Self::Other
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn numbers_take_the_forms_a_browser_gives_them() {
        let answers: BTreeMap<String, BTreeMap<String, Vec<u64>>> =
            serde_json::from_str(include_str!("../tests/fixtures/plurals.json")).unwrap();
        assert_eq!(answers.len(), Language::ALL.len());

        for (code, forms) in answers {
            let language = Language::from_tag(&code).unwrap();
            for (form, counts) in forms {
                for count in counts {
                    let ours = Plural::of(language, count).suffix();
                    assert_eq!(ours, form, "{count} in {code}");
                }
            }
        }
    }
}
