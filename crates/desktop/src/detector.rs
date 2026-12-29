//! What somebody does at this computer, for the user interface.

use std::{path::PathBuf, rc::Rc, sync::Arc};

use reqwest::Client;
use tokio::{runtime::Handle, sync::watch};
use veyvox_activity::{Options, Watcher};
use veyvox_protocol::Activity;
use veyvox_ui::{Binding, Detector, Program, Wait};

/// Begins to look what somebody does. `folder` is for what is fetched, `http` for fetching
/// it from others than the server.
pub(crate) fn detector(folder: PathBuf, http: Client) -> Rc<dyn Detector> {
    let watcher = Watcher::start(&Handle::current(), Options { folder, http });

    Rc::new(Computer(Rc::new(watcher)))
}

struct Computer(Rc<Watcher>);

impl Detector for Computer {
    fn activities(&self) -> watch::Receiver<Vec<Activity>> {
        self.0.activities()
    }

    fn bind(&self, games: Vec<Binding>) {
        let games = games.into_iter().map(|game| veyvox_activity::Binding {
            name: game.name,
            process: game.process,
        });
        self.0.bind(games.collect());
    }

    fn programs(&self) -> Wait<Vec<Program>> {
        let watcher = Rc::clone(&self.0);
        Box::pin(async move { watcher.programs().await.into_iter().map(program).collect() })
    }

    fn unknown_programs(&self) -> Vec<Program> {
        self.0.unknown_programs().into_iter().map(program).collect()
    }

    fn icon(&self, game: &str) -> Wait<Option<Arc<[u8]>>> {
        let (watcher, game) = (Rc::clone(&self.0), game.to_owned());
        Box::pin(async move { watcher.icon(&game).await })
    }

    fn hides_music(&self) -> watch::Receiver<bool> {
        self.0.hides_music()
    }
}

fn program(program: veyvox_activity::Program) -> Program {
    Program {
        label: program.label,
        process: program.process,
    }
}
