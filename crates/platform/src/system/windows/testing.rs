//! A place in the registry for one test.

use std::sync::atomic::{AtomicU32, Ordering};

use windows_registry::CURRENT_USER;

/// Nothing that Windows reads. It is gone together with this.
pub(crate) struct Root {
    pub(crate) path: String,
}

impl Root {
    pub(crate) fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let (process, count) = (std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let path = format!(r"Software\Veyvox tests {process}-{count}");
        CURRENT_USER.create(&path).unwrap();
        Self { path }
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = CURRENT_USER.remove_tree(&self.path);
    }
}
