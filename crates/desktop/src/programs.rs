//! The programs beside this one.

use std::{path::Path, sync::Arc};

use serde::{Serialize, de::DeserializeOwned};
use veyvox_call::player::LIGHTER;
use veyvox_link::process::{Program, keep_running, run_once};
use veyvox_native::{attachments::Lighter, programs::Run};

/// What the program for calls is called, and the setting that says where it is instead.
const PROGRAM: &str = "veyvox-call";
const LOCATION: &str = "VEYVOX_CALL_PROGRAM";

/// The program for calls, told what it is started for. It is there once per argument.
pub(crate) fn media<Order, Said>(argument: impl Into<String>) -> Run<Order, Said>
where
    Order: Serialize + Send + Sync + 'static,
    Said: DeserializeOwned + Send + 'static,
{
    let argument = argument.into();
    Arc::new(move |news| {
        let program = find()?.with_argument(argument.clone());
        Some(Box::pin(keep_running(program, news, |news| news)))
    })
}

fn find() -> Option<Program> {
    let program = Program::find(PROGRAM, LOCATION, |name| std::env::var(name).ok())?;
    Some(with_settings(program))
}

/// What makes films lighter: the same program, once for each.
pub(crate) fn lighter() -> Lighter {
    let text = |path: &Path| path.to_str().map(str::to_owned);
    Arc::new(move |from, to, tell| {
        let program = find()
            .zip(text(&from))
            .zip(text(&to))
            .map(|((program, from), to)| {
                program
                    .with_argument(LIGHTER)
                    .with_argument(from)
                    .with_argument(to)
            });
        Box::pin(async move {
            let Some(program) = program else {
                return false;
            };
            // Whoever is told about it may be gone, and then this is about to be dropped.
            let hear = |percent| {
                let _ = tell.send(percent);
            };
            let done = run_once(&program, hear).await;
            done.inspect_err(|error| tracing::warn!(%error, "no film gets lighter"))
                .unwrap_or(false)
        })
    })
}

/// Lets a program know the same settings of the system as the app. It is a part of it: sound
/// and pictures need many of them, and none is a secret.
pub(crate) fn with_settings(program: Program) -> Program {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .fold(program, |program, (name, value)| {
            program.with_variable(name, value)
        })
}
