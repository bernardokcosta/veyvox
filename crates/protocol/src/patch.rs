use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A field of a request that changes something: left out, emptied with `null`, or set.
///
/// Fields of this type need `#[serde(default)]`, and where they are written also
/// `#[serde(skip_serializing_if = "Patch::is_keep")]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Patch<T> {
    /// The field was not sent: keep what there is.
    #[default]
    Keep,
    /// The field was `null`.
    Clear,
    /// The field has a value.
    Set(T),
}

impl<T> Patch<T> {
    /// The new value, or `None` to keep the old one.
    pub fn change(self) -> Option<Option<T>> {
        match self {
            Self::Keep => None,
            Self::Clear => Some(None),
            Self::Set(value) => Some(Some(value)),
        }
    }

    /// The value after the change.
    pub fn apply(self, old: Option<T>) -> Option<T> {
        self.change().unwrap_or(old)
    }

    /// Whether the field is left out.
    pub const fn is_keep(&self) -> bool {
        matches!(self, Self::Keep)
    }

    /// Whether the field was sent.
    pub const fn is_change(&self) -> bool {
        !self.is_keep()
    }
}

impl<T: Serialize> Serialize for Patch<T> {
    /// JSON has no way to leave a field out from the inside, so [`Patch::Keep`] has to be
    /// skipped where the field is.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Set(value) => serializer.serialize_some(value),
            Self::Keep | Self::Clear => serializer.serialize_none(),
        }
    }
}

/// What is there afterwards, or nothing.
impl<T> From<Option<T>> for Patch<T> {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Clear, Self::Set)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Patch<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Option::deserialize(deserializer).map(Self::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Body {
        #[serde(default, skip_serializing_if = "Patch::is_keep")]
        topic: Patch<String>,
    }

    fn topic(json: &str) -> Patch<String> {
        serde_json::from_str::<Body>(json).unwrap().topic
    }

    #[test]
    fn a_missing_field_a_null_and_a_value_are_three_things() {
        assert_eq!(topic("{}"), Patch::Keep);
        assert_eq!(topic(r#"{"topic":null}"#), Patch::Clear);
        assert_eq!(topic(r#"{"topic":"x"}"#), Patch::Set("x".to_owned()));
    }

    #[test]
    fn a_change_is_written_as_it_is_read() {
        for json in ["{}", r#"{"topic":null}"#, r#"{"topic":"x"}"#] {
            let body = Body { topic: topic(json) };
            assert_eq!(serde_json::to_string(&body).unwrap(), json);
        }
    }

    #[test]
    fn apply_keeps_empties_or_replaces() {
        assert_eq!(Patch::Keep.apply(Some(1)), Some(1));
        assert_eq!(Patch::Clear.apply(Some(1)), None);
        assert_eq!(Patch::Set(2).apply(Some(1)), Some(2));
    }
}
