//! The graphics card.

use std::{
    marker::PhantomData,
    sync::{Arc, OnceLock},
};

use parking_lot::Mutex;
use windows::{
    Wdk::Graphics::Direct3D::{
        D3DKMT_SCHEDULINGPRIORITYCLASS_ABOVE_NORMAL, D3DKMTSetProcessSchedulingPriorityClass,
    },
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11_BIND_FLAG, D3D11_CPU_ACCESS_FLAG, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_RESOURCE_MISC_FLAG, D3D11_SDK_VERSION,
                D3D11_TEXTURE2D_DESC, D3D11_USAGE, D3D11_USAGE_DEFAULT, D3D11CreateDevice,
                ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
                ID3D11VideoContext1, ID3D11VideoDevice,
            },
            Dxgi::{
                Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
        },
        Media::MediaFoundation::{
            IMFDXGIDeviceManager, MF_VERSION, MFCreateDXGIDeviceManager, MFSTARTUP_LITE, MFStartup,
        },
        System::{
            Com::CoIncrementMTAUsage,
            LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Threading::{
                GetCurrentProcess, GetCurrentThread, SetThreadPriority,
                THREAD_PRIORITY_ABOVE_NORMAL,
            },
        },
    },
    core::{Error, Interface as _, PCWSTR, Result, w},
};

use super::convert::Reader;
use crate::Size;

/// The device of a graphics card. Every thread may use it.
pub(super) struct Card {
    pub(super) device: ID3D11Device,
    pub(super) context: ID3D11DeviceContext,
    pub(super) video: ID3D11VideoDevice,
    pub(super) converting: ID3D11VideoContext1,
    turn: ID3D11Multithread,
    /// How codecs get the device. Made for the first of them.
    manager: OnceLock<Result<IMFDXGIDeviceManager>>,
    /// Brings pictures to the memory of the computer.
    pub(super) reader: Mutex<Option<Reader>>,
}

// SAFETY: what Direct3D 11 and the manager give can be used from every thread. The bindings
// say so for each of these types but the manager, whose documentation does.
unsafe impl Send for Card {}
// SAFETY: see above. The contexts are used by several threads at once because the card is told
// to take one call after another.
unsafe impl Sync for Card {}

/// As long as it exists, no other thread uses the card.
pub(super) struct Alone<'a> {
    turn: &'a ID3D11Multithread,
    on_this_thread: PhantomData<*const ()>,
}

impl Drop for Alone<'_> {
    fn drop(&mut self) {
        // SAFETY: it was entered when this was made, on the same thread.
        unsafe { self.turn.Leave() };
    }
}

/// Says what a texture is.
#[derive(Debug, Clone, Copy)]
pub(super) struct About {
    pub(super) size: Size,
    pub(super) format: DXGI_FORMAT,
    pub(super) usage: D3D11_USAGE,
    pub(super) bind: D3D11_BIND_FLAG,
    pub(super) access: D3D11_CPU_ACCESS_FLAG,
    pub(super) misc: D3D11_RESOURCE_MISC_FLAG,
}

impl About {
    /// One that the card reads and writes.
    pub(super) fn new(size: Size, format: DXGI_FORMAT, bind: D3D11_BIND_FLAG) -> Self {
        Self {
            size,
            format,
            usage: D3D11_USAGE_DEFAULT,
            bind,
            access: D3D11_CPU_ACCESS_FLAG::default(),
            misc: D3D11_RESOURCE_MISC_FLAG::default(),
        }
    }
}

/// Goes before others on the card.
///
/// What is done for a picture of a share takes a millisecond. Behind the pictures of a game that
/// has the card for itself it waits for tens of them, and who watches sees a few a second. A
/// higher class made no difference when it was measured.
fn go_first(device: &ID3D11Device) -> Result<()> {
    /// Of -7 to 7.
    const FIRST: i32 = 7;

    // SAFETY: the handle is this process itself and always there.
    let status = unsafe {
        D3DKMTSetProcessSchedulingPriorityClass(
            GetCurrentProcess(),
            D3DKMT_SCHEDULINGPRIORITYCLASS_ABOVE_NORMAL,
        )
    };
    let device: IDXGIDevice = device.cast()?;
    // SAFETY: it takes a number.
    unsafe { device.SetGPUThreadPriority(FIRST)? };
    status.ok()
}

/// Lets this thread go before others on the processor, for as long as it runs.
pub(super) fn hurry() {
    // SAFETY: the handle is this thread itself and always there.
    let result = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    if let Err(error) = result {
        tracing::debug!(%error, "a thread for pictures is like all others");
    }
}

impl Card {
    fn open() -> Result<Arc<Self>> {
        use_com()?;
        let (mut device, mut context) = (None, None);
        // SAFETY: the places live until the calls return.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )?;
        }
        let device = device.ok_or_else(Error::empty)?;
        let context = context.ok_or_else(Error::empty)?;
        if let Err(error) = go_first(&device) {
            tracing::debug!(%error, "pictures wait like all others on the card");
        }

        let turn: ID3D11Multithread = context.cast()?;
        // SAFETY: it takes nothing of ours.
        let _ = unsafe { turn.SetMultithreadProtected(true) };
        Ok(Arc::new(Self {
            video: device.cast()?,
            converting: context.cast()?,
            device,
            context,
            turn,
            manager: OnceLock::new(),
            reader: Mutex::new(None),
        }))
    }

    /// The card of this computer. A new device if the last one is gone, which happens when a
    /// driver is updated or fails.
    pub(super) fn get() -> Result<Arc<Self>> {
        static CURRENT: Mutex<Option<Arc<Card>>> = Mutex::new(None);
        let mut current = CURRENT.lock();
        if let Some(card) = current.as_ref().filter(|card| !card.is_gone()) {
            return Ok(Arc::clone(card));
        }
        let card = Self::open()?;
        *current = Some(Arc::clone(&card));
        Ok(card)
    }

    /// How codecs get the device.
    pub(super) fn manager(&self) -> Result<&IMFDXGIDeviceManager> {
        let made = self.manager.get_or_init(|| {
            use_media()?;
            let (mut token, mut manager) = (0, None);
            // SAFETY: the places live until the calls return.
            unsafe {
                MFCreateDXGIDeviceManager(&raw mut token, &raw mut manager)?;
                let manager = manager.ok_or_else(Error::empty)?;
                manager.ResetDevice(&self.device, token)?;
                Ok(manager)
            }
        });
        made.as_ref().map_err(Clone::clone)
    }

    /// Whether nothing works with it any more.
    pub(super) fn is_gone(&self) -> bool {
        // SAFETY: it takes nothing.
        unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }

    /// Keeps other threads from the card, for work of several steps that would not notice if
    /// something changed in between.
    pub(super) fn alone(&self) -> Alone<'_> {
        // SAFETY: it is left again when what is returned is dropped, which is on this thread.
        unsafe { self.turn.Enter() };
        Alone {
            turn: &self.turn,
            on_this_thread: PhantomData,
        }
    }

    /// Makes a texture.
    pub(super) fn texture(&self, about: &About) -> Result<ID3D11Texture2D> {
        let about = D3D11_TEXTURE2D_DESC {
            Width: about.size.width,
            Height: about.size.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: about.format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: about.usage,
            BindFlags: about.bind.0.cast_unsigned(),
            CPUAccessFlags: about.access.0.cast_unsigned(),
            MiscFlags: about.misc.0.cast_unsigned(),
        };
        let mut texture = None;
        // SAFETY: the description and the place live until the call returns.
        unsafe {
            self.device
                .CreateTexture2D(&raw const about, None, Some(&raw mut texture))?;
        }
        texture.ok_or_else(Error::empty)
    }
}

/// Makes COM usable, on every thread that did not choose how to use it.
fn use_com() -> Result<()> {
    static USED: OnceLock<Result<()>> = OnceLock::new();
    // SAFETY: it takes nothing of ours. What it gives is only needed to undo it, which never
    // happens.
    USED.get_or_init(|| unsafe { CoIncrementMTAUsage() }.map(drop))
        .clone()
}

/// The parts of Media Foundation that are used. Some editions of Windows come without them,
/// so the program is linked in a way that it starts there.
const MEDIA: [PCWSTR; 3] = [w!("mfplat.dll"), w!("mf.dll"), w!("mfreadwrite.dll")];

/// Makes Media Foundation usable. Nothing of it may be called before this said that it is
/// there.
pub(super) fn use_media() -> Result<()> {
    static USED: OnceLock<Result<()>> = OnceLock::new();
    USED.get_or_init(|| {
        use_com()?;
        for part in MEDIA {
            // SAFETY: the name is a text that ends with a zero. It stays loaded.
            unsafe { LoadLibraryExW(part, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }?;
        }
        // SAFETY: it takes nothing of ours.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use windows::Wdk::Graphics::Direct3D::{
        D3DKMT_SCHEDULINGPRIORITYCLASS, D3DKMTGetProcessSchedulingPriorityClass,
    };

    use super::*;

    #[test]
    fn the_card_takes_what_is_shared_before_other_things() {
        // Computers without a card have nothing to prefer.
        let Ok(card) = Card::get() else {
            return;
        };
        let device: IDXGIDevice = card.device.cast().unwrap();
        let mut class = D3DKMT_SCHEDULINGPRIORITYCLASS::default();
        // SAFETY: the handle is this process, and the place lives until the call returns.
        let (priority, status) = unsafe {
            (
                device.GetGPUThreadPriority().unwrap(),
                D3DKMTGetProcessSchedulingPriorityClass(GetCurrentProcess(), &raw mut class),
            )
        };

        assert_eq!(priority, 7);
        assert!(status.is_ok());
        assert_eq!(class, D3DKMT_SCHEDULINGPRIORITYCLASS_ABOVE_NORMAL);
    }
}
