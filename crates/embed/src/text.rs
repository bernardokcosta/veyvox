//! Text, as CEF has it.

use cef::{CefString, CefStringUserfree};

/// What CEF gave.
pub(crate) fn read(text: &CefStringUserfree) -> String {
    CefString::from(text).to_string()
}

/// What CEF shows, if it does.
pub(crate) fn seen(text: Option<&CefString>) -> String {
    text.map_or_else(String::new, ToString::to_string)
}
