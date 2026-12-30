//! What says how the page looks as an app on a device, in every language.

use anyhow::Result;
use serde_json::json;
use veyvox_locale::{Catalog, Language};

/// The sentence about Veyvox.
pub(crate) const DESCRIPTION: &str = "common:app.description";
/// The colour behind everything, in the dark.
const COLOR: &str = "#0b0b10";

pub(crate) fn name(language: Language) -> String {
    format!("manifest-{}.webmanifest", language.code())
}

/// It is the same app in every language: only the words are others.
pub(crate) fn write(language: Language) -> Result<String> {
    let icon = |name: &str, side: u16| {
        json!({
            "src": format!("/icons/{name}.png"),
            "sizes": format!("{side}x{side}"),
            "type": "image/png",
        })
    };
    let mut cut_by_the_device = icon("icon-maskable-512", 512);
    cut_by_the_device["purpose"] = "maskable".into();
    let tag = match language {
        Language::Pt => "pt-BR",
        Language::Zh => "zh-Hans",
        language => language.code(),
    };
    Ok(serde_json::to_string(&json!({
        "name": "Veyvox",
        "short_name": "Veyvox",
        "description": Catalog::load(language).get(DESCRIPTION),
        "lang": tag,
        "dir": if language.is_rtl() { "rtl" } else { "ltr" },
        "display": "standalone",
        "start_url": "/",
        "theme_color": COLOR,
        "background_color": COLOR,
        "icons": [icon("icon-192", 192), icon("icon-512", 512), cut_by_the_device],
    }))?)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn every_language_describes_the_same_app() {
        for language in Language::ALL {
            let manifest: Value = serde_json::from_str(&write(*language).unwrap()).unwrap();
            assert_eq!(manifest["start_url"], "/");
            assert_ne!(manifest["description"].as_str().unwrap(), "");
        }
        let arabic: Value = serde_json::from_str(&write(Language::Ar).unwrap()).unwrap();
        assert_eq!(arabic["dir"], "rtl");
    }
}
