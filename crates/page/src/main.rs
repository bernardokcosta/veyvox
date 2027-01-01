//! Makes the page for browsers: the program `veyvox-web`, what binds it to a browser, its
//! style, and everything around that. See the section about the page in
//! `docs/systems/clients.md`.
//!
//! `cargo run -p veyvox-page -- <folder>`, and `--fast` for one that is only tried out: it is
//! built sooner, but much larger.

mod files;
mod manifest;
mod program;

use std::{env, fs, path::PathBuf};

use anyhow::{Context as _, Result, bail};
use veyvox_locale::{Catalog, Language};

use crate::files::Files;

const HELP: &str = "Usage: veyvox-page <folder> [--fast]";
/// The page itself, with places for the names of everything else.
const PAGE: &str = include_str!("../../web/page/index.html");
const START: &str = include_str!("../../web/page/start.js");
/// Runs on the thread of the sound.
const VOICE: &str = include_str!("../../web/page/voice.js");
/// What the filter for voices learned. Its name changes only with the model, and a browser loads
/// it with the first call.
const MODEL: (&str, &[u8]) = (
    "models/deep-filter-net-3.bin",
    include_bytes!("../../voice/model/deep-filter-net-3.bin"),
);
/// Loaded with the first game: what stands beside one everywhere, and what only browsers need.
const GAMES: [&str; 2] = [
    veyvox_pages::frame::SCRIPT,
    include_str!("../../web/page/games.js"),
];
const OLD_APP: &str = include_str!("../../web/page/old-app.css");
const WORKER: &str = include_str!("../../web/page/sw.js");
/// Where every language is. A page loads the one it needs, and keeps only that.
const TEXTS: &str = "texts";
/// Shows what the server tells a browser while the page is not open.
const NOTIFICATIONS: &str = include_str!("../../web/page/push-sw.js");
/// Pictures, sounds and letters. They have the same name in every version.
const STILL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/assets");
const STILL_FOLDERS: [&str; 3] = ["fonts", "icons", "sounds"];

/// Dioxus keeps every style an element ever had when its `style` changes, for those that are
/// written one by one. Here they always come together, and what is left out is gone, as in the
/// app: otherwise what was hidden stays hidden.
const STYLES_ADDED: &str = "node.setAttribute(field,value);for(let prop in existingStyles)\
    if(!node.style.getPropertyValue(prop))node.style.setProperty(prop,existingStyles[prop]);";
const STYLES_SET: &str = "node.setAttribute(field,value);";

fn main() -> Result<()> {
    let (mut folder, mut is_fast) = (None, false);
    for word in env::args().skip(1) {
        match word.as_str() {
            "--fast" => is_fast = true,
            word if folder.is_none() && !word.starts_with('-') => {
                folder = Some(PathBuf::from(word));
            }
            _ => bail!(HELP),
        }
    }
    let folder = folder.context(HELP)?;

    let work = tempfile::tempdir()?;
    program::build(is_fast, work.path())?;
    let mut assets = Files::default();
    assets.add_folder(work.path())?;
    assets.change(STYLES_ADDED, STYLES_SET)?;
    assets.add("start.js", START);
    assets.add("voice.js", VOICE);
    assets.add("games.js", GAMES.concat());
    assets.add("voice.wasm", program::voice()?);
    assets.add("style.css", [veyvox_ui::STYLE, OLD_APP].concat());
    for language in Language::ALL {
        let name = format!("{TEXTS}/{}.json", language.code());
        assets.add(&name, Catalog::file(*language));
    }

    let page = page(assets)?;
    page.write(&folder, !is_fast)?;
    println!("{}", folder.display());
    Ok(())
}

/// Everything that the server delivers. `assets` are the files whose names change with what
/// is in them.
fn page(assets: Files) -> Result<Files> {
    let place = format!("assets/{}", assets.version());
    let mut kept = Files::default();
    kept.add_below(&place, assets);
    for language in Language::ALL {
        kept.add(&manifest::name(*language), manifest::write(*language)?);
    }
    let english = Catalog::load(Language::En);
    let index = PAGE
        .replace("{{description}}", english.get(manifest::DESCRIPTION))
        .replace("{{assets}}", &format!("/{place}"));
    kept.add("index.html", index);

    let texts = format!("/{place}/{TEXTS}/");
    let names = kept.names().map(|name| format!("'/{name}'"));
    let names: Vec<_> = names.filter(|name| !name.contains(&texts)).collect();
    let worker = WORKER
        .replace("{{texts}}", &texts)
        .replace("{{version}}", &kept.version())
        .replace("'{{files}}'", &names.join(", "));
    let mut all = kept;
    // The browser loads them when it needs them.
    for name in STILL_FOLDERS {
        let mut folder = Files::default();
        folder.add_folder(&fs::canonicalize(STILL)?.join(name))?;
        all.add_below(name, folder);
    }
    all.add(MODEL.0, MODEL.1);
    all.add("push-sw.js", NOTIFICATIONS);
    all.add("sw.js", worker);
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assets(program: &str) -> Files {
        let mut assets = Files::default();
        assets.add("page.js", program);
        assets.add("start.js", START);
        assets.add("texts/pt.json", "{}");
        assets
    }

    fn made(program: &str) -> Files {
        page(assets(program)).unwrap()
    }

    #[test]
    fn the_page_loads_its_own_files() {
        let assets = assets("1");
        let place = format!("/assets/{}", assets.version());
        let page = made("1");
        let index = page.text("index.html").unwrap();

        assert!(index.contains(&format!("src=\"{place}/page.js\"")));
        assert!(!index.contains("{{"));
        assert!(page.text(&format!("{}/page.js", &place[1..])).is_some());
    }

    #[test]
    fn the_worker_keeps_the_page_in_every_language_but_no_pictures() {
        let page = made("1");
        let worker = page.text("sw.js").unwrap();

        assert!(!worker.contains("{{"));
        assert!(worker.contains("'/index.html'"));
        for language in Language::ALL {
            assert!(worker.contains(&format!("'/{}'", manifest::name(*language))));
        }
        assert!(!worker.contains("/icons/"));
        assert!(!worker.contains("/models/"));
        assert!(!worker.contains("/pt.json"));
        assert!(worker.contains("/texts/'"));
        assert!(page.text("push-sw.js").is_some());
    }

    #[test]
    fn pictures_sounds_and_letters_keep_their_names() {
        let page = made("1");
        for name in [
            "icons/logo.png",
            "sounds/mute.ogg",
            "fonts/InterVariable.woff2",
            "models/deep-filter-net-3.bin",
        ] {
            assert!(page.names().any(|found| found == name), "{name}");
        }
    }

    #[test]
    fn another_program_makes_another_worker() {
        let worker = |program| made(program).text("sw.js").unwrap().to_owned();

        assert_eq!(worker("1"), worker("1"));
        assert_ne!(worker("1"), worker("2"));
    }
}
