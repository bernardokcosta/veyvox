//! The licences of the crates that something is made of.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env,
    fmt::Write as _,
    fs,
    path::Path,
    process::Command,
};

use anyhow::{Context as _, Result};
use serde_json::Value;

use crate::{run::output, staging};

/// What people install begins with these.
pub(crate) const APPS: &[&str] = &[
    "veyvox-desktop",
    "veyvox-call-host",
    "veyvox-embed",
    "veyvox-android",
];
/// What a browser loads.
pub(crate) const PAGE: &[&str] = &["veyvox-web", "veyvox-worklet"];
/// What runs on a server.
pub(crate) const SERVER: &[&str] = &["veyvox", "veyvox-media", "veyvox-play", "veyvox-game-js"];
/// How the names of files with a licence begin.
const NAMES: [&str; 4] = ["LICEN", "UNLICEN", "COPYING", "NOTICE"];

/// All those of some programs as one text: which crates there are, and what their authors ask to pass on.
/// It is for all systems together, so a package also names some that are not in it.
///
/// # Errors
///
/// If cargo fails or a file cannot be read.
pub(crate) fn licences(programs: &[&str]) -> Result<String> {
    let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo
        .args(["metadata", "--format-version", "1", "--locked"])
        .current_dir(staging::repository());
    let about: Value = serde_json::from_str(&output(&mut cargo)?)?;
    let crates = used(&about, programs).context("cargo describes the crates in another way")?;

    let mut list = String::from(
        "Veyvox is made with these crates. The source of each one is at\n\
         https://crates.io/crates/NAME/VERSION, and that of those that Veyvox changed is in\n\
         the folder vendor of its repository.\n\n",
    );
    // Many have the very same text.
    let mut texts: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for (name, it) in &crates {
        writeln!(list, "{name} {}  {}", it.version, it.licence)?;
        for text in texts_in(it.folder)? {
            texts.entry(text).or_default().insert(name);
        }
    }
    for (text, names) in texts {
        let names: Vec<_> = names.into_iter().collect();
        let line = "-".repeat(80);
        write!(list, "\n{line}\n{}\n{line}\n\n{text}\n", names.join(", "))?;
    }
    Ok(list)
}

struct Used<'a> {
    version: &'a str,
    licence: &'a str,
    folder: &'a Path,
}

/// What is in the programs, without what only tests and builds need. Nothing if this is not
/// what cargo says otherwise.
fn used<'a>(about: &'a Value, programs: &[&str]) -> Option<Vec<(&'a str, Used<'a>)>> {
    let by_id = |list: &'_ Value| -> Option<HashMap<String, Value>> {
        let entries = list.as_array()?.iter();
        entries
            .map(|it| Some((it["id"].as_str()?.to_owned(), it.clone())))
            .collect()
    };
    let needs = by_id(&about["resolve"]["nodes"])?;
    let packages = about["packages"].as_array()?;

    let mut open: Vec<_> = packages
        .iter()
        .filter(|it| it["name"].as_str().is_some_and(|it| programs.contains(&it)))
        .filter_map(|it| it["id"].as_str().map(str::to_owned))
        .collect();
    let mut found = BTreeSet::new();
    while let Some(id) = open.pop() {
        for need in needs.get(&id)?["deps"].as_array()? {
            let mut kinds = need["dep_kinds"].as_array()?.iter();
            if kinds.any(|it| it["kind"].is_null()) {
                open.extend(
                    need["pkg"]
                        .as_str()
                        .filter(|it| !found.contains(*it))
                        .map(str::to_owned),
                );
            }
        }
        found.insert(id);
    }

    let mut crates = Vec::new();
    for package in packages {
        let name = package["name"].as_str()?;
        if !found.contains(package["id"].as_str()?) || name.starts_with("veyvox") {
            continue;
        }
        let used = Used {
            version: package["version"].as_str()?,
            licence: package["license"].as_str().unwrap_or("see its text"),
            folder: Path::new(package["manifest_path"].as_str()?).parent()?,
        };
        crates.push((name, used));
    }
    crates.sort_by_key(|(name, it)| (*name, it.version));
    Some(crates)
}

fn texts_in(folder: &Path) -> Result<Vec<String>> {
    let mut texts = Vec::new();
    for file in fs::read_dir(folder)? {
        let file = file?;
        let name = file.file_name().to_string_lossy().to_uppercase();
        if NAMES.iter().any(|it| name.starts_with(it)) && file.file_type()?.is_file() {
            let text = String::from_utf8_lossy(&fs::read(file.path())?).replace('\r', "");
            texts.push(text.trim_end().to_owned());
        }
    }
    Ok(texts)
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::*;

    static ALL: LazyLock<String> = LazyLock::new(|| {
        let programs = [APPS, PAGE, SERVER].concat();
        licences(&programs).unwrap()
    });

    #[test]
    fn every_system_finds_the_crates_and_texts_of_its_programs() {
        for name in [
            "dioxus-native",
            "stylo",
            "windows-core",
            "objc2",
            "jni",
            "dioxus-web",
            "axum",
        ] {
            assert!(ALL.contains(&format!("\n{name} ")), "{name} is missing");
        }
        assert!(ALL.contains("Permission is hereby granted, free of charge"));
        assert!(ALL.contains("Mozilla Public License Version 2.0"));
        // Only the tests are written with it.
        assert!(!ALL.contains("\nrstest "));
    }

    /// Veyvox is AGPL-3.0-only. What cannot be together with that cannot be in it.
    #[test]
    fn no_crate_has_a_licence_that_does_not_fit() {
        let good = [
            "MIT",
            "Apache-2.0",
            "BSD-2-Clause",
            "BSD-3-Clause",
            "0BSD",
            "ISC",
            "Zlib",
            "BSL-1.0",
            "MPL-2.0",
            "Unicode-3.0",
            "Unicode-DFS-2016",
            "CC0-1.0",
            "MIT-0",
            "Unlicense",
            "CDLA-Permissive-2.0",
            "BlueOak-1.0.0",
        ];
        let list = ALL.split("\n\n").nth(1).unwrap();
        for line in list.lines() {
            let (_, licence) = line.split_once("  ").unwrap();
            // Of several to choose from one is enough. All the others are needed.
            let fits = licence.split(" AND ").all(|part| {
                let mut choices = part.split([' ', '/', '(', ')']);
                choices.any(|it| good.contains(&it))
            });
            assert!(fits, "{line}");
        }
    }
}
