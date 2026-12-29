//! The programs beside this one.

use std::sync::Arc;

use serde::{Serialize, de::DeserializeOwned};
use veyvox_link::process::{Program, keep_running};
use veyvox_native::programs::Run;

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
        let program = Program::find(PROGRAM, LOCATION, |name| std::env::var(name).ok())?;
        let program = with_settings(program.with_argument(argument.clone()));
        Some(Box::pin(keep_running(program, news, |news| news)))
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
