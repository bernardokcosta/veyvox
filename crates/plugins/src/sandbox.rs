//! What all games share: the compiler and the rules of the sandbox.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::Arc,
};

use parking_lot::Mutex;
use wasmtime::{Config, Engine, Module, WasmBacktraceDetails};

use crate::{cache::Compiled, clock::Clock};

/// The stack of the code of a game, in bytes. An engine in the module, which itself
/// calls deeply, needs a lot.
pub(crate) const MAX_STACK: usize = 4 * 1024 * 1024;

/// There is no sandbox, or a module does not fit into it. The text is for admins.
#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    /// This machine cannot run games.
    #[error("the sandbox does not work here: {0}")]
    Unusable(String),
    /// It is no module, or it needs something that is not allowed.
    #[error("not a module that can run here: {0}")]
    Module(String),
}

/// Compiles modules, and stops the ones that take too long.
pub struct Sandbox {
    pub(crate) engine: Engine,
    pub(crate) clock: Arc<Clock>,
    compiled: Arc<Compiled>,
    /// One module is compiled at a time: it takes all processors, and what was
    /// compiled before belongs to one module.
    compiling: Mutex<()>,
}

/// A module that is ready to run, as often as somebody likes.
#[derive(Clone)]
pub struct Program {
    pub(crate) module: Module,
    /// What the module reads before anything else.
    pub(crate) script: Option<Arc<str>>,
}

impl Program {
    /// The same program, which first reads this text as a message. It is how a game
    /// written in another language gets to the module that understands the language.
    #[must_use]
    pub fn with_script(&self, script: impl Into<Arc<str>>) -> Self {
        Self {
            module: self.module.clone(),
            script: Some(script.into()),
        }
    }
}

impl Sandbox {
    /// Prepares the sandbox.
    ///
    /// # Errors
    ///
    /// Fails if this machine cannot run it.
    pub fn new() -> Result<Self, SandboxError> {
        let unusable = |error: String| SandboxError::Unusable(error);
        let compiled = Arc::new(Compiled::default());
        let mut config = Config::new();
        config
            .epoch_interruption(true)
            .max_wasm_stack(MAX_STACK)
            // Unused, but it must not be smaller.
            .async_stack_size(MAX_STACK)
            .wasm_backtrace_details(WasmBacktraceDetails::Disable)
            .enable_incremental_compilation(Arc::clone(&compiled) as _)
            .map_err(|error| unusable(error.to_string()))?;

        let engine = Engine::new(&config).map_err(|error| unusable(error.to_string()))?;
        let clock = Clock::start(engine.clone()).map_err(|error| unusable(error.to_string()))?;
        Ok(Self {
            engine,
            clock,
            compiled,
            compiling: Mutex::default(),
        })
    }

    /// Makes a module ready to run. This takes seconds for a large one, except if the
    /// result of the last time is in `cache`, a directory for this module alone.
    ///
    /// # Errors
    ///
    /// Fails if it is no module that can run here.
    pub fn compile(&self, module: &[u8], cache: Option<&Path>) -> Result<Program, SandboxError> {
        let _one_at_a_time = self.compiling.lock();
        let path = cache.map(|directory| directory.join(self.cache_name(module)));

        self.compiled.load(path.as_deref());
        let made = Module::from_binary(&self.engine, module);
        if let Err(error) = self.compiled.store(path.as_deref()) {
            tracing::warn!(%error, "what was compiled for games could not be kept");
        }

        made.map(|module| Program {
            module,
            script: None,
        })
        .map_err(|error| SandboxError::Module(format!("{error:#}")))
    }

    /// Another module, compiler or processor needs another file.
    fn cache_name(&self, module: &[u8]) -> String {
        let mut hasher = DefaultHasher::new();
        self.engine
            .precompile_compatibility_hash()
            .hash(&mut hasher);
        module.hash(&mut hasher);
        format!("{:016x}.compiled", hasher.finish())
    }
}
