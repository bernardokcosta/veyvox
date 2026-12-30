//! Pictures for another process, on the card.

use std::sync::Arc;

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_TIMEOUT},
        Graphics::{
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
                D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX, D3D11_RESOURCE_MISC_SHARED_NTHANDLE,
                ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::{
                Common::DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SHARED_RESOURCE_READ,
                DXGI_SHARED_RESOURCE_WRITE, IDXGIKeyedMutex, IDXGIResource1,
            },
        },
    },
    core::{Error, HRESULT, HSTRING, Interface as _, Result},
};

use super::{
    bring::Bringer,
    card::{About, Card},
    surface::Colours,
};
use crate::{Picture, Problem, Size, show::new_name};

/// Both processes take turns with the same key.
pub(super) const KEY: u64 = 0;
/// The other process only copies the picture. If that takes longer than this, in milliseconds,
/// the picture is left out.
const PATIENCE: u32 = 8;

/// The name of the texture, for programs of the same person that are signed in at the same
/// time.
pub(super) fn shared_name(name: &str) -> HSTRING {
    HSTRING::from(format!("Local\\{name}"))
}

/// Waits for the turn of this process. `false` if the other needs too long.
pub(super) fn take_turn(turn: &IDXGIKeyedMutex, patience: u32) -> Result<bool> {
    let wait = |code: u32| HRESULT(code.cast_signed());
    // SAFETY: it takes only numbers. Neither of the two is an error for the bindings, so it is
    // asked for what it says exactly.
    let result = unsafe {
        (windows::core::Interface::vtable(turn).AcquireSync)(turn.as_raw(), KEY, patience)
    };
    if result == wait(WAIT_TIMEOUT.0) {
        return Ok(false);
    }
    if result == wait(WAIT_ABANDONED.0) {
        // The other process failed with its turn. Nothing works with this any more.
        return Err(Error::from_hresult(result));
    }
    result.ok()?;
    Ok(true)
}

/// A texture that another process copies pictures of one size out of.
pub(super) struct Door {
    name: String,
    pub(super) card: Arc<Card>,
    shared: ID3D11Texture2D,
    turn: IDXGIKeyedMutex,
    /// The name lasts for as long as this does.
    handle: HANDLE,
}

// SAFETY: everything in it can be used from every thread, and the handle is only a number.
unsafe impl Send for Door {}

/// What textures that are shown are.
pub(super) fn about(size: Size) -> About {
    let bind = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
    About::new(size, DXGI_FORMAT_B8G8R8A8_UNORM, bind)
}

impl Door {
    pub(super) fn open(size: Size) -> Result<Self> {
        let card = Card::get()?;
        let shared = card.texture(&About {
            misc: D3D11_RESOURCE_MISC_SHARED_NTHANDLE | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX,
            ..about(size)
        })?;
        let turn = shared.cast()?;
        let name = new_name();
        let access = DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE;
        // SAFETY: the name lives until the call returns.
        let handle = unsafe {
            shared.cast::<IDXGIResource1>()?.CreateSharedHandle(
                None,
                access.0,
                &shared_name(&name),
            )?
        };
        Ok(Self {
            name,
            card,
            shared,
            turn,
            handle,
        })
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// Lets `copy` put a whole picture into the texture, unless the other process needs too
    /// long.
    pub(super) fn publish(
        &self,
        copy: impl FnOnce(&ID3D11DeviceContext, &ID3D11Texture2D),
    ) -> Result<()> {
        if !take_turn(&self.turn, PATIENCE)? {
            return Ok(());
        }
        copy(&self.card.context, &self.shared);
        // SAFETY: it is our turn, and nothing is asked for but to go on.
        unsafe {
            self.card.context.Flush();
            self.turn.ReleaseSync(KEY)
        }
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        // SAFETY: it was made for this, and nobody uses it afterwards.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

/// Shows pictures of one size.
pub(crate) struct CardShow {
    door: Door,
    size: Size,
    /// The other process sees only complete pictures: they are made here first.
    own: ID3D11Texture2D,
    bringer: Bringer,
}

impl CardShow {
    pub(crate) fn new(size: Size) -> std::result::Result<Self, Problem> {
        Self::open(size).map_err(|error| cannot_share(&error))
    }

    fn open(size: Size) -> Result<Self> {
        let door = Door::open(size)?;
        Ok(Self {
            own: door.card.texture(&about(size))?,
            door,
            size,
            bringer: Bringer::default(),
        })
    }

    pub(crate) fn name(&self) -> &str {
        self.door.name()
    }

    pub(crate) fn show(&mut self, picture: &Arc<dyn Picture>) -> std::result::Result<(), Problem> {
        self.write(picture).map_err(|error| cannot_show(&error))
    }

    fn write(&mut self, picture: &Arc<dyn Picture>) -> Result<()> {
        self.bringer.bring(
            &self.door.card,
            picture,
            &self.own,
            self.size,
            Colours::Screen,
        )?;
        self.door.publish(|context, shared| {
            // SAFETY: both textures are of the same size and format.
            unsafe { context.CopyResource(shared, &self.own) };
        })
    }
}

pub(super) fn cannot_share(error: &Error) -> Problem {
    tracing::info!(%error, "pictures cannot be shared on the graphics card");
    Problem::Failed
}

pub(super) fn cannot_show(error: &Error) -> Problem {
    tracing::warn!(%error, "a picture cannot be shown");
    Problem::Failed
}
