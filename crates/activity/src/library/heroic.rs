//! Heroic: games of Epic, GOG and Amazon, and those that were added by hand. Each shop has
//! lists of its own.

use std::{collections::HashMap, path::Path};

use serde_json::Value;

use super::{
    Folder, host_path,
    launchers::{Installed, programs},
};
use crate::files::{json, said};

/// The games in a folder with Heroic's settings.
pub(super) fn games(settings: &Path) -> Vec<Installed> {
    [epic, gog, amazon, by_hand]
        .iter()
        .flat_map(|shop| shop(settings))
        .collect()
}

fn game(
    shop: &str,
    app: &str,
    name: &str,
    folder: Option<&Path>,
    program: Option<&str>,
) -> Installed {
    Installed {
        id: format!("heroic-{shop}-{app}"),
        name: name.to_owned(),
        programs: programs([program]),
        folder: folder.map(|folder| Folder::new(folder.to_owned())),
        picture: None,
    }
}

/// `{ "<app>": { title, install_path, executable } }`
fn epic(settings: &Path) -> Vec<Installed> {
    let installed = json(&settings.join("legendaryConfig/legendary/installed.json"));
    let installed = installed.as_ref().and_then(Value::as_object);

    installed
        .into_iter()
        .flatten()
        .filter_map(|(app, about)| {
            let folder = said(about.get("install_path")).and_then(host_path);
            let program = said(about.get("executable"));
            Some(game(
                "epic",
                app,
                said(about.get("title"))?,
                folder,
                program,
            ))
        })
        .collect()
}

/// `{ installed: [{ appName, install_path }] }`. Names are in the library, or else in the
/// file GOG puts beside the game, which also says what to run.
fn gog(settings: &Path) -> Vec<Installed> {
    let installed = json(&settings.join("gog_store/installed.json"));
    let library = json(&settings.join("gog_store/library.json"));
    let names = names(list(library.as_ref(), "games"), &["app_name"]);

    list(installed.as_ref(), "installed")
        .iter()
        .filter_map(|entry| {
            let app = said(entry.get("appName"))?;
            let folder = said(entry.get("install_path"));
            let about = folder
                .and_then(|folder| json(&Path::new(folder).join(format!("goggame-{app}.info"))));
            let name = names.get(app).copied();
            let name = name.or_else(|| said(about.as_ref()?.get("name")))?;
            let program = about.as_ref().and_then(first_task);
            Some(game("gog", app, name, folder.and_then(host_path), program))
        })
        .collect()
}

/// What a game of GOG runs: the task marked as the main one, or else the first.
fn first_task(about: &Value) -> Option<&str> {
    let tasks = list(Some(about), "playTasks");
    let main = tasks
        .iter()
        .find(|task| task.get("isPrimary") == Some(&Value::Bool(true)));

    said(main.or_else(|| tasks.first())?.get("path"))
}

/// `[{ id, path }]`, with the names in the library.
fn amazon(settings: &Path) -> Vec<Installed> {
    let installed = json(&settings.join("nile_config/nile/installed.json"));
    let library = json(&settings.join("store_cache/nile_library.json"));
    let games = library.as_ref().and_then(Value::as_array);
    let games = games.map_or_else(|| list(library.as_ref(), "library"), Vec::as_slice);
    let names = names(games, &["app_name", "id"]);

    let installed = installed.as_ref().and_then(Value::as_array);
    installed
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let app = said(entry.get("id"))?;
            let folder = said(entry.get("path")).and_then(host_path);
            Some(game("amazon", app, names.get(app)?, folder, None))
        })
        .collect()
}

/// `{ games: [{ app_name, title, install: { executable } }] }`
fn by_hand(settings: &Path) -> Vec<Installed> {
    let library = json(&settings.join("sideload_apps/library.json"));

    list(library.as_ref(), "games")
        .iter()
        .filter_map(|entry| {
            let app = said(entry.get("app_name"))?;
            let name = said(entry.get("title"))?;
            let program = said(entry.pointer("/install/executable"));
            let folder = program.and_then(host_path).and_then(Path::parent);
            Some(game("sideload", app, name, folder, program))
        })
        .collect()
}

fn list<'a>(value: Option<&'a Value>, name: &str) -> &'a [Value] {
    let list = value.and_then(|value| value.get(name)?.as_array());
    list.map_or(&[], Vec::as_slice)
}

/// The names of games by the first of these ids they have.
fn names<'a>(games: &'a [Value], ids: &[&str]) -> HashMap<&'a str, &'a str> {
    let games = games.iter().filter_map(|game| {
        let id = ids.iter().find_map(|id| said(game.get(id)))?;
        Some((id, said(game.get("title"))?))
    });

    games.collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;

    fn write(settings: &Path, name: &str, value: &Value) {
        let file = settings.join(name);
        fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        fs::write(file, value.to_string()).expect("written");
    }

    #[test]
    fn games_of_every_shop_are_read() {
        let folder = tempfile::tempdir().expect("a folder");
        let epic = json!({
            "Sugar": {
                "title": "Rocket Racing",
                "install_path": "/games/RR",
                "executable": "Binaries/Win64/RocketRacing.exe",
            },
            "Broken": 5,
        });
        write(
            folder.path(),
            "legendaryConfig/legendary/installed.json",
            &epic,
        );
        let gog = json!({"installed": [{"appName": "1", "install_path": "/games/gog"}]});
        write(folder.path(), "gog_store/installed.json", &gog);
        let gog = json!({"games": [{"app_name": "1", "title": "GOG Game"}]});
        write(folder.path(), "gog_store/library.json", &gog);
        let amazon = json!([{"id": "a1", "path": "/games/amz"}, {"id": "a2"}]);
        write(folder.path(), "nile_config/nile/installed.json", &amazon);
        let amazon = json!({"library": [{"id": "a1", "title": "Amazon Game"}]});
        write(folder.path(), "store_cache/nile_library.json", &amazon);
        let side = json!({"games": [
            {"app_name": "x", "title": "Side Game", "install": {"executable": "/games/side/Side.exe"}},
        ]});
        write(folder.path(), "sideload_apps/library.json", &side);

        let expected = [
            game(
                "epic",
                "Sugar",
                "Rocket Racing",
                Some(Path::new("/games/RR")),
                Some("rocketracing.exe"),
            ),
            game("gog", "1", "GOG Game", Some(Path::new("/games/gog")), None),
            game(
                "amazon",
                "a1",
                "Amazon Game",
                Some(Path::new("/games/amz")),
                None,
            ),
            game(
                "sideload",
                "x",
                "Side Game",
                Some(Path::new("/games/side")),
                Some("side.exe"),
            ),
        ];
        assert_eq!(games(folder.path()), expected);
        assert_eq!(expected[0].id, "heroic-epic-Sugar");
    }

    #[test]
    fn a_game_of_gog_can_be_named_by_its_own_file() {
        let folder = tempfile::tempdir().expect("a folder");
        let install = folder.path().join("Game");
        let about = json!({
            "name": "From File",
            "playTasks": [{"path": "Setup.exe"}, {"isPrimary": true, "path": r"bin\Real.exe"}],
        });
        write(&install, "goggame-7.info", &about);
        let installed =
            json!({"installed": [{"appName": "7", "install_path": install}, {"appName": "8"}]});
        write(folder.path(), "gog_store/installed.json", &installed);

        let games = games(folder.path());
        assert_eq!(games.len(), 1, "one without a name is none");
        assert_eq!(
            (&*games[0].name, &games[0].programs),
            ("From File", &vec!["real.exe".to_owned()])
        );
    }

    #[test]
    fn broken_files_have_no_games() {
        let folder = tempfile::tempdir().expect("a folder");
        for name in [
            "gog_store/installed.json",
            "nile_config/nile/installed.json",
        ] {
            write(folder.path(), name, &json!("text"));
        }
        fs::create_dir_all(folder.path().join("sideload_apps")).expect("a folder");
        fs::write(folder.path().join("sideload_apps/library.json"), "not json").expect("written");

        assert_eq!(games(folder.path()), []);
    }
}
