//! Games and music that a script says, so that nothing of this computer is in the pictures.

use std::{env, fs, future::ready, path::PathBuf, rc::Rc, sync::Arc};

use anyhow::Context;
use serde::Deserialize;
use tokio::sync::watch;
use veyvox_protocol::{Activity, ActivityKind, ActivityTimestamps};
use veyvox_ui::{Binding, Detector, Program, Wait};

/// What somebody does, as `VEYVOX_STAGE_ACTIVITY` says it in JSON.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Said {
    activities: Vec<Activity>,
    /// The names of programs. A game somebody ties to one runs.
    programs: Vec<String>,
    unknown_programs: Vec<String>,
    hides_music: bool,
    /// A file with the picture of every game.
    icon: Option<PathBuf>,
}

/// What does not find out anything itself.
pub(crate) fn detector() -> anyhow::Result<Rc<dyn Detector>> {
    let said = match env::var("VEYVOX_STAGE_ACTIVITY") {
        Ok(said) => serde_json::from_str(&said).context("cannot read VEYVOX_STAGE_ACTIVITY")?,
        Err(_) => Said::default(),
    };

    Ok(Rc::new(Fake {
        activities: watch::Sender::new(said.activities.clone()),
        hides_music: watch::Sender::new(said.hides_music),
        icon: said
            .icon
            .as_ref()
            .and_then(|file| fs::read(file).ok())
            .map(Arc::from),
        said,
    }))
}

struct Fake {
    said: Said,
    activities: watch::Sender<Vec<Activity>>,
    hides_music: watch::Sender<bool>,
    icon: Option<Arc<[u8]>>,
}

impl Detector for Fake {
    fn activities(&self) -> watch::Receiver<Vec<Activity>> {
        self.activities.subscribe()
    }

    fn bind(&self, games: Vec<Binding>) {
        let programs = self.said.programs.iter().chain(&self.said.unknown_programs);
        let programs: Vec<_> = programs.collect();
        let running = games
            .iter()
            .filter(|game| programs.contains(&&game.process));
        let running = running.map(|game| Activity {
            timestamps: Some(ActivityTimestamps::default()),
            ..Activity::new(ActivityKind::Playing, game.name.clone())
        });
        let activities = running
            .chain(self.said.activities.iter().cloned())
            .collect();
        self.activities.send_if_modified(|told| {
            let is_new = *told != activities;
            *told = activities;
            is_new
        });
    }

    fn programs(&self) -> Wait<Vec<Program>> {
        Box::pin(ready(self.said.programs.iter().map(program).collect()))
    }

    fn unknown_programs(&self) -> Vec<Program> {
        self.said.unknown_programs.iter().map(program).collect()
    }

    fn icon(&self, _game: &str) -> Wait<Option<Arc<[u8]>>> {
        Box::pin(ready(self.icon.clone()))
    }

    fn hides_music(&self) -> watch::Receiver<bool> {
        self.hides_music.subscribe()
    }
}

fn program(name: impl AsRef<str>) -> Program {
    let name = name.as_ref();
    Program {
        label: name.trim_end_matches(".exe").to_owned(),
        process: name.to_owned(),
    }
}
