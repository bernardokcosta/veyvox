//! What Chromium needs on macOS before anything of it can be called.
//!
//! The app has this program beside its own, and Chromium in another folder. So nothing here
//! is where Chromium would look for it, and one program is enough for all of its processes:
//! the usual ones differ in what they are allowed to do, and nobody signed these for that.

use std::{
    ffi::{CString, c_char, c_int, c_void},
    os::unix::ffi::OsStrExt as _,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Context as _, Result, ensure};
use cef::{
    MainArgs,
    application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol},
    load_library,
};
use libloading::{Library, Symbol};
use objc2::{
    ClassType as _, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObjectProtocol},
};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEvent};

/// Chromium, in the folder that the app names.
pub(crate) const FRAMEWORK: &str = "Chromium Embedded Framework.framework";
const LIBRARY: &str = "Chromium Embedded Framework";
const SANDBOX: &str = "Libraries/libcef_sandbox.dylib";
/// Says which of the processes this is, and is only missing for the first.
const TYPE: &[u8] = b"--type=";

type Initialize = unsafe extern "C" fn(c_int, *mut *mut c_char) -> *mut c_void;

/// Loads Chromium. A process that Chromium started goes into its sandbox before that.
///
/// # Errors
///
/// If something is not there. Without a sandbox nothing is loaded.
#[expect(unsafe_code, reason = "calls to macOS and Chromium")]
pub(crate) fn load(chromium: &Path, arguments: &MainArgs) -> Result<()> {
    let framework = chromium.join(FRAMEWORK);
    let is_first = !std::env::args_os().any(|it| it.as_bytes().starts_with(TYPE));
    if !is_first {
        // SAFETY: It is a part of Chromium that does nothing when it is loaded, and the
        // function is what `cef_sandbox_mac.h` says. The arguments are those of `main`.
        let context = unsafe {
            let library = Library::new(framework.join(SANDBOX)).context("the sandbox")?;
            let initialize: Symbol<'_, Initialize> = library.get(b"cef_sandbox_initialize\0")?;
            let context = initialize(arguments.argc, arguments.argv);
            // It is there for as long as the process.
            std::mem::forget(library);
            context
        };
        ensure!(!context.is_null(), "there is no sandbox");
    }
    let library = framework.join(LIBRARY);
    let library = CString::new(library.as_os_str().as_bytes())?;
    // SAFETY: The path ends with a zero and is there during the call.
    let is_loaded = unsafe { load_library(Some(&*library.as_ptr().cast())) };
    ensure!(is_loaded == 1, "Chromium cannot be loaded");
    Ok(())
}

/// Becomes an app that nobody sees: Chromium takes events only from one that says when it
/// is handling another.
#[expect(unsafe_code, reason = "a call to macOS")]
pub(crate) fn become_app() -> Result<()> {
    MainThreadMarker::new().context("this is not the first thread")?;
    // SAFETY: The class is one of `NSApplication`, which makes the one app of a process of
    // the class that is asked first.
    let app: Retained<Unseen> = unsafe { msg_send![Unseen::class(), sharedApplication] };
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    Ok(())
}

/// Whether an event is being handled. A process has one app.
static IS_HANDLING: AtomicBool = AtomicBool::new(false);

define_class!(
    /// The app of this process.
    // SAFETY: `NSApplication` can have subclasses, and this one is no `Drop`.
    #[unsafe(super(NSApplication))]
    #[thread_kind = MainThreadOnly]
    struct Unseen;

    impl Unseen {
        #[expect(unsafe_code, reason = "a call to macOS")]
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let was_handling = IS_HANDLING.swap(true, Ordering::Relaxed);
            // SAFETY: It is the method of `NSApplication` that this one stands for.
            let () = unsafe { msg_send![super(self), sendEvent: event] };
            IS_HANDLING.store(was_handling, Ordering::Relaxed);
        }
    }

    // SAFETY: It has all of the methods.
    unsafe impl NSObjectProtocol for Unseen {}

    // SAFETY: The same.
    unsafe impl CrAppProtocol for Unseen {
        #[unsafe(method(isHandlingSendEvent))]
        fn is_handling_send_event(&self) -> Bool {
            IS_HANDLING.load(Ordering::Relaxed).into()
        }
    }

    // SAFETY: The same.
    unsafe impl CrAppControlProtocol for Unseen {
        #[unsafe(method(setHandlingSendEvent:))]
        fn set_handling_send_event(&self, is_handling: Bool) {
            IS_HANDLING.store(is_handling.as_bool(), Ordering::Relaxed);
        }
    }

    // SAFETY: It asks for nothing more.
    unsafe impl CefAppProtocol for Unseen {}
);
