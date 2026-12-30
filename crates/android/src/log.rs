//! What the app says about itself goes to the log of the phone.

use std::{
    ffi::{CStr, CString, c_char, c_int},
    io,
};

use tracing::{Level, Metadata};
use tracing_subscriber::{
    EnvFilter, Layer as _, fmt::MakeWriter, layer::SubscriberExt as _, util::SubscriberInitExt as _,
};
use veyvox_native::troubles::Told;

/// Without a computer nobody can say something else.
const FILTER: &str = "warn,veyvox_android=info,veyvox_video=info,veyvox_audio=info";
/// `android_LogPriority`.
const DEBUG: c_int = 3;
const INFO: c_int = 4;
const WARN: c_int = 5;
const ERROR: c_int = 6;
const TAG: &CStr = c"Veyvox";

#[link(name = "log")]
#[expect(unsafe_code, reason = "the log of the phone has a C interface")]
unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

/// The second time does nothing: a push may come before the app.
pub(crate) fn begin() {
    let log = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .without_time()
        .with_level(false)
        .with_writer(Log)
        .with_filter(EnvFilter::new(FILTER));
    let _ = tracing_subscriber::registry()
        .with(log)
        .with(Told)
        .try_init();
}

struct Log;

struct Line {
    priority: c_int,
    text: Vec<u8>,
}

impl<'writer> MakeWriter<'writer> for Log {
    type Writer = Line;

    fn make_writer(&'writer self) -> Line {
        Line {
            priority: INFO,
            text: Vec::new(),
        }
    }

    fn make_writer_for(&'writer self, about: &Metadata<'_>) -> Line {
        let priority = match *about.level() {
            Level::ERROR => ERROR,
            Level::WARN => WARN,
            Level::INFO => INFO,
            Level::DEBUG | Level::TRACE => DEBUG,
        };
        Line {
            priority,
            text: Vec::new(),
        }
    }
}

impl io::Write for Line {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.text.extend(bytes.iter().filter(|byte| **byte != 0));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let Ok(text) = CString::new(self.text.trim_ascii_end()) else {
            return;
        };
        #[expect(unsafe_code, reason = "the log of the phone has a C interface")]
        // SAFETY: both texts end with a zero and are there until this comes back.
        unsafe {
            __android_log_write(self.priority, TAG.as_ptr(), text.as_ptr());
        }
    }
}
