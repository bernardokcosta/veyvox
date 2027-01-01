//! How Chromium is set up.

use std::{
    ffi::c_int,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, ensure};
use cef::{
    App, BrowserProcessHandler, CefString, CommandLine, ImplApp, ImplBrowserProcessHandler,
    ImplCommandLine as _, LogSeverity, RenderProcessHandler, Settings, WrapApp,
    WrapBrowserProcessHandler, api_hash, args::Args, execute_process, initialize, rc::Rc as _,
    run_message_loop, sys, wrap_app, wrap_browser_process_handler,
};
use tracing_subscriber::EnvFilter;

use crate::{end::end, link, pages, renderer::Renderer};

/// Where Chromium is, if that is not beside this program.
#[cfg(not(windows))]
const CHROMIUM: &str = "VEYVOX_EMBED_ENGINE";
/// Nothing is heard if this is set, for tests.
const MUTE: &str = "VEYVOX_EMBED_MUTE";

/// What Chromium does without. It never talks to anybody but for the pages, and has no
/// windows, no profile and no accounts.
const SWITCHES: [&str; 15] = [
    "disable-background-networking",
    "disable-breakpad",
    "disable-component-update",
    "disable-default-apps",
    "disable-domain-reliability",
    "disable-extensions",
    "disable-spell-checking",
    "disable-sync",
    "metrics-recording-only",
    "no-default-browser-check",
    "no-first-run",
    "no-pings",
    // Whoever plays with others is not to stand still while somebody looks elsewhere.
    "disable-background-timer-throttling",
    // A picture is there as soon as everything in it is drawn, and never without the newest.
    "run-all-compositor-stages-before-draw",
    "disable-new-content-rendering-timeout",
];
/// Parts of it that would do something nobody asked for: keys of the keyboard for media are
/// for other programs, and there is nobody to translate or to cast for.
const NO_FEATURES: &str = "GlobalMediaControls,HardwareMediaKeyHandling,MediaRouter,\
                           PictureInPicture,Translate";

wrap_app! {
    struct Engine {
        is_mute: bool,
    }

    impl App {
        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            let is_first = crate::text::seen(process_type).is_empty();
            let Some(command_line) = command_line.filter(|_| is_first) else {
                return;
            };
            for switch in SWITCHES {
                command_line.append_switch(Some(&switch.into()));
            }
            let with_value = [
                ("disable-features", NO_FEATURES),
                // Whoever opens a game or presses play wants to hear it.
                ("autoplay-policy", "no-user-gesture-required"),
            ];
            for (switch, value) in with_value {
                command_line.append_switch_with_value(Some(&switch.into()), Some(&value.into()));
            }
            // It has no window, but would still fail without a display. This is not the way for
            // everybody, as an X server is also the way to the graphics card.
            if cfg!(target_os = "linux") && std::env::var_os("DISPLAY").is_none() {
                let (switch, value) = ("ozone-platform", "headless");
                command_line.append_switch_with_value(Some(&switch.into()), Some(&value.into()));
            }
            if self.is_mute {
                command_line.append_switch(Some(&"mute-audio".into()));
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(First::new(self.is_mute))
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(Renderer::new())
        }
    }
}

wrap_browser_process_handler! {
    struct First {
        is_mute: bool,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            match link::open() {
                Ok(outside) => pages::begin(outside, self.is_mute),
                Err(problem) => {
                    tracing::error!(%problem, "the app cannot be heard");
                    end(1);
                }
            }
        }
    }
}

/// Runs this process, whichever it is of those that Chromium has.
pub(crate) fn run(sandbox: *mut u8) -> c_int {
    #[cfg(windows)]
    crate::windows::be_exact();
    #[cfg(target_os = "macos")]
    if let Err(problem) = load() {
        // Nothing is there yet that could write it.
        eprintln!("{problem:#}");
        return 1;
    }
    // What was compiled and what is there have to be the same.
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let arguments = Args::new();
    let is_mute = std::env::var_os(MUTE).is_some();
    let mut app = Engine::new(is_mute);
    let code = execute_process(Some(arguments.as_main_args()), Some(&mut app), sandbox);
    if code >= 0 {
        return code;
    }

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    match run_first(&arguments, &mut app, sandbox) {
        Ok(()) => 0,
        Err(problem) => {
            tracing::error!("{problem:#}");
            1
        }
    }
}

#[cfg(target_os = "macos")]
fn load() -> Result<()> {
    let chromium = chromium().context("nobody says where Chromium is")?;
    crate::mac::load(&chromium, Args::new().as_main_args())
}

#[cfg(not(windows))]
fn chromium() -> Option<PathBuf> {
    std::env::var_os(CHROMIUM).map(PathBuf::from)
}

/// Runs the process that the app started. Ends with the app, see [`link`].
fn run_first(arguments: &Args, app: &mut App, sandbox: *mut u8) -> Result<()> {
    let folder = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .context("the folder for what is needed only now is not named")?;
    ensure!(folder.is_absolute(), "a folder has to be named in full");

    #[cfg(target_os = "macos")]
    crate::mac::become_app()?;
    let settings = with_places(settings(&folder));
    let is_ready = initialize(
        Some(arguments.as_main_args()),
        Some(&settings),
        Some(app),
        sandbox,
    );
    ensure!(
        is_ready == 1,
        "CEF does not start: {}",
        cef::get_exit_code()
    );
    run_message_loop();
    Ok(())
}

fn settings(folder: &Path) -> Settings {
    Settings {
        // Nothing of a page is written anywhere: without a path for a cache it is in memory.
        root_cache_path: folder.to_string_lossy().as_ref().into(),
        windowless_rendering_enabled: 1,
        // Nobody opens a door by starting this in another way.
        command_line_args_disabled: 1,
        log_severity: LogSeverity::ERROR,
        log_file: folder.join("cef.log").to_string_lossy().as_ref().into(),
        background_color: 0xff00_0000,
        ..Settings::default()
    }
}

/// Windows has everything in one folder.
#[cfg(windows)]
const fn with_places(settings: Settings) -> Settings {
    settings
}

/// What is not code is beside the library, not beside this program.
#[cfg(target_os = "linux")]
fn with_places(settings: Settings) -> Settings {
    let Some(chromium) = chromium() else {
        return settings;
    };
    Settings {
        resources_dir_path: chromium.to_string_lossy().as_ref().into(),
        locales_dir_path: chromium.join("locales").to_string_lossy().as_ref().into(),
        ..settings
    }
}

/// There is no app of its own for the other processes: they run this program too.
#[cfg(target_os = "macos")]
fn with_places(settings: Settings) -> Settings {
    let framework = chromium().map(|chromium| chromium.join(crate::mac::FRAMEWORK));
    let own = std::env::current_exe().unwrap_or_default();
    Settings {
        framework_dir_path: framework
            .unwrap_or_default()
            .to_string_lossy()
            .as_ref()
            .into(),
        browser_subprocess_path: own.to_string_lossy().as_ref().into(),
        ..settings
    }
}
