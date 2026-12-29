//! Bottles: each bottle has a file with the programs in it.

use std::path::Path;

use serde_json::Value;

use super::{
    Folder, host_path,
    launchers::{Installed, programs},
    yaml,
};
use crate::files;

/// The games in a folder with bottles.
pub(super) fn games(bottles: &Path) -> impl Iterator<Item = Installed> {
    let names = files::names_in(bottles).into_iter();
    names.flat_map(|name| in_bottle(&bottles.join(&name), &name))
}

fn in_bottle(bottle: &Path, called: &str) -> Vec<Installed> {
    let about = files::list(&bottle.join("bottle.yml"));
    let about = about.map_or(Value::Null, |text| yaml::read(&text));
    let list = ["External_Programs", "Programs"]
        .iter()
        .find_map(|name| about.get(*name)?.as_object());

    let games = list.into_iter().flatten().filter_map(|(key, program)| {
        let text = |name| program.get(name).and_then(Value::as_str);
        let programs = programs([text("executable"), text("path")]);
        let name = files::said(program.get("name")).unwrap_or(key);
        let picture = bottle.join("icons").join(format!("{name}.png"));

        (!programs.is_empty()).then(|| Installed {
            id: format!("bottles-{called}-{key}"),
            name: name.to_owned(),
            programs,
            folder: text("path")
                .and_then(host_path)
                .and_then(Path::parent)
                .map(|folder| Folder::new(folder.to_owned())),
            picture: picture.is_file().then_some(picture),
        })
    });

    games.collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_programs_of_a_bottle_are_games() {
        let folder = tempfile::tempdir().expect("a folder");
        let bottle = folder.path().join("Farm");
        fs::create_dir_all(bottle.join("icons")).expect("a folder");
        fs::create_dir_all(folder.path().join("Empty")).expect("a folder");
        let about = r"
Name: Farm
External_Programs:
  Stardew Valley:
    name: Stardew Valley
    executable: Stardew Valley.exe
    path: C:\GOG Games\Stardew Valley\Stardew Valley.exe
  Native:
    name: Hosted
    executable: Hosted.exe
    path: /home/alice/bottles/Farm/drive_c/Hosted/Hosted.exe
  NoProgram:
    name: Nothing
";
        fs::write(bottle.join("bottle.yml"), about).expect("written");
        fs::write(bottle.join("icons/Stardew Valley.png"), "png").expect("written");

        let games: Vec<_> = games(folder.path()).collect();

        assert_eq!(games.len(), 2);
        let find = |id: &str| games.iter().find(|game| game.id == id).expect("a game");
        let farm = find("bottles-Farm-Stardew Valley");
        assert_eq!(farm.programs, ["stardew valley.exe"]);
        assert_eq!(farm.folder, None, "Wine has its own drives");
        assert_eq!(
            farm.picture,
            Some(bottle.join("icons").join("Stardew Valley.png"))
        );
        let hosted = find("bottles-Farm-Native");
        assert_eq!((&*hosted.name, &hosted.picture), ("Hosted", &None));
        let folder = hosted.folder.as_ref().map(|folder| folder.path.clone());
        assert_eq!(
            folder,
            Some("/home/alice/bottles/Farm/drive_c/Hosted".into())
        );
    }
}
