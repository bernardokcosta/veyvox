//! A small picture over the button in the taskbar.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{
            Shell::{ITaskbarList3, TaskbarList},
            WindowsAndMessaging::{CreateIcon, DestroyIcon, HICON},
        },
    },
    core::{HSTRING, Result},
};

use crate::{
    badge::{SIZE, dot},
    identity::Identity,
};

pub(crate) struct Shown {
    taskbar: Option<ITaskbarList3>,
}

impl Shown {
    pub(crate) const fn new(_identity: &Identity) -> Self {
        Self { taskbar: None }
    }

    pub(crate) fn show(&mut self, window: &impl HasWindowHandle, count: u32, description: &str) {
        let handle = window.window_handle().map(|it| it.as_raw());
        let Ok(RawWindowHandle::Win32(handle)) = handle else {
            return;
        };
        let window = HWND(handle.hwnd.get() as *mut _);
        if let Err(error) = self.try_show(window, count, description) {
            tracing::warn!(%error, "the taskbar does not show how many messages wait");
        }
    }

    fn try_show(&mut self, window: HWND, count: u32, description: &str) -> Result<()> {
        let taskbar = if let Some(taskbar) = &self.taskbar {
            taskbar
        } else {
            self.taskbar.insert(taskbar()?)
        };
        let icon = (count > 0).then(Icon::dot).transpose()?;
        let handle = icon.as_ref().map_or_else(HICON::default, |icon| icon.0);
        let description = HSTRING::from(description);
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: The window belongs to this thread. Windows copies the picture and the
        // text before it returns, and no picture means that there shall be none.
        unsafe {
            taskbar.SetOverlayIcon(window, handle, &description)
        }
    }
}

/// The window has used COM on this thread already.
fn taskbar() -> Result<ITaskbarList3> {
    #[expect(unsafe_code, reason = "calls to Windows")]
    // SAFETY: The class is the one that has this interface.
    unsafe {
        let taskbar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        taskbar.HrInit()?;
        Ok(taskbar)
    }
}

struct Icon(HICON);

impl Icon {
    fn dot() -> Result<Self> {
        let mut pixels = dot();
        // Windows wants blue first.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        // The old mask says nothing, as every pixel says itself how much it covers.
        let mask = vec![0_u8; (SIZE * SIZE / 8) as usize];
        let size = SIZE.cast_signed();
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: Both pictures have as many bytes as their size and depth say, and are
        // only read during the call.
        unsafe { CreateIcon(None, size, size, 1, 32, mask.as_ptr(), pixels.as_ptr()) }.map(Self)
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "a call to Windows")]
        // SAFETY: This made it, and nobody else has it.
        let result = unsafe { DestroyIcon(self.0) };
        if let Err(error) = result {
            tracing::debug!(%error, "a picture stays in memory");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_makes_a_picture_of_the_dot() {
        assert!(!Icon::dot().unwrap().0.is_invalid());
    }
}
