//! Packs the catalogs, one file per language, so that a program carries them all and
//! unpacks the one in use.

use std::{
    collections::BTreeMap,
    env,
    error::Error,
    fs::{self, File},
    path::Path,
};

use flate2::{Compression, write::DeflateEncoder};
use serde_json::{Value, json};

/// Those of the web client, as long as there is one, and those only native clients need.
const CATALOGS: [&str; 2] = ["../../packages/web/src/locales", "texts"];
/// How they write dates and numbers. `scripts/locale-formats.mjs` writes it.
const FORMATS: &str = "formats.json";

fn main() -> Result<(), Box<dyn Error>> {
    for catalogs in CATALOGS {
        println!("cargo::rerun-if-changed={catalogs}");
    }
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={FORMATS}");
    let out = env::var("OUT_DIR")?;
    let formats: Value = serde_json::from_slice(&fs::read(FORMATS)?)?;

    for language in fs::read_dir(CATALOGS[0])? {
        let language = language?.file_name();
        let mut texts = BTreeMap::new();
        for catalogs in CATALOGS {
            for catalog in fs::read_dir(Path::new(catalogs).join(&language))? {
                let catalog = catalog?.path();
                let tree = serde_json::from_slice(&fs::read(&catalog)?)?;
                flatten(&format!("{}:", name(&catalog)), tree, &mut texts)?;
            }
        }
        let formats = language.to_str().and_then(|language| formats.get(language));
        let packed = File::create(Path::new(&out).join(&language))?;
        let mut packed = DeflateEncoder::new(packed, Compression::best());
        serde_json::to_writer(&mut packed, &json!({ "texts": texts, "formats": formats }))?;
        packed.finish()?;
    }
    Ok(())
}

fn name(path: &Path) -> &str {
    path.file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
}

/// `{"login": {"title": "…"}}` in `auth.json` becomes `auth:login.title`.
fn flatten(
    prefix: &str,
    tree: Value,
    texts: &mut BTreeMap<String, String>,
) -> Result<(), Box<dyn Error>> {
    let Value::Object(entries) = tree else {
        return Err(format!("{prefix} is no object").into());
    };
    for (key, value) in entries {
        match value {
            Value::String(text) => {
                texts.insert(format!("{prefix}{key}"), text);
            }
            tree => flatten(&format!("{prefix}{key}."), tree, texts)?,
        }
    }
    Ok(())
}
