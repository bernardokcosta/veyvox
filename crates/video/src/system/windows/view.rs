//! Pictures of another process on the card, as a texture of OpenGL.
//!
//! What draws the window uses OpenGL, and cards let that have textures of Direct3D
//! (`WGL_NV_DX_interop2`, which those of every maker have). Between the two is a copy that only
//! this process has: the other one is never kept waiting for something to be drawn.

use std::{
    cell::RefCell,
    ffi::c_void,
    mem::transmute,
    ptr::null_mut,
    rc::{Rc, Weak},
};

use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_DEFAULT, D3D11CreateDevice, ID3D11Device, ID3D11Device1,
                ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::{DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIKeyedMutex},
            OpenGL::{
                GL_TEXTURE_2D, HGLRC, glDeleteTextures, glGenTextures, wglGetCurrentContext,
                wglGetProcAddress,
            },
        },
    },
    core::{BOOL, Error, Interface as _, PCSTR, Result, s},
};

use super::share::{KEY, shared_name, take_turn};
use crate::{Place, Problem, Size};

/// The other process only copies a picture. If that takes longer than this, in milliseconds,
/// the last one is shown again.
const PATIENCE: u32 = 4;
/// OpenGL only reads.
const READ_ONLY: u32 = 0;

type OpenDevice = unsafe extern "system" fn(*mut c_void) -> *mut c_void;
type CloseDevice = unsafe extern "system" fn(*mut c_void) -> BOOL;
type Register = unsafe extern "system" fn(*mut c_void, *mut c_void, u32, u32, u32) -> *mut c_void;
type Unregister = unsafe extern "system" fn(*mut c_void, *mut c_void) -> BOOL;
type Lock = unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> BOOL;

/// The functions of the extension.
#[derive(Clone, Copy)]
struct Functions {
    open: OpenDevice,
    close: CloseDevice,
    register: Register,
    unregister: Unregister,
    lock: Lock,
    unlock: Lock,
}

/// What Windows gives for the name of a function.
type Found = unsafe extern "system" fn() -> isize;

impl Functions {
    /// Those of the context of this thread.
    fn load() -> Result<Self> {
        let find = |name: PCSTR| {
            // SAFETY: the name ends with a zero.
            unsafe { wglGetProcAddress(name) }.ok_or_else(Error::empty)
        };
        // SAFETY: these are the types that the extension gives the functions of these names.
        unsafe {
            Ok(Self {
                open: transmute::<Found, OpenDevice>(find(s!("wglDXOpenDeviceNV"))?),
                close: transmute::<Found, CloseDevice>(find(s!("wglDXCloseDeviceNV"))?),
                register: transmute::<Found, Register>(find(s!("wglDXRegisterObjectNV"))?),
                unregister: transmute::<Found, Unregister>(find(s!("wglDXUnregisterObjectNV"))?),
                lock: transmute::<Found, Lock>(find(s!("wglDXLockObjectsNV"))?),
                unlock: transmute::<Found, Lock>(find(s!("wglDXUnlockObjectsNV"))?),
            })
        }
    }
}

/// Direct3D for what OpenGL of this thread shows. It takes longer to open than a picture is
/// shown, so everything that is shown at the same time has the same one.
struct Desk {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    functions: Functions,
    opengl: HGLRC,
    door: *mut c_void,
}

thread_local! {
    static DESK: RefCell<Weak<Desk>> = const { RefCell::new(Weak::new()) };
}

impl Desk {
    /// The one that is there, as long as it works, or another one.
    fn get() -> Result<Rc<Self>> {
        let open = DESK.with_borrow(Weak::upgrade);
        if let Some(desk) = open.filter(|desk| desk.works()) {
            return Ok(desk);
        }
        let desk = Rc::new(Self::open()?);
        DESK.replace(Rc::downgrade(&desk));
        Ok(desk)
    }

    fn open() -> Result<Self> {
        let functions = Functions::load()?;
        let (device, context) = device()?;
        // SAFETY: the device is there, and the context is that of this thread. It is closed
        // when this is dropped.
        let (door, opengl) = unsafe { ((functions.open)(device.as_raw()), wglGetCurrentContext()) };
        if door.is_null() {
            return Err(Error::from_thread());
        }
        Ok(Self {
            device,
            context,
            functions,
            opengl,
            door,
        })
    }

    /// Whether OpenGL is still the same, and the card did not fail.
    fn works(&self) -> bool {
        // SAFETY: they take nothing.
        self.is_current() && unsafe { self.device.GetDeviceRemovedReason() }.is_ok()
    }

    fn is_current(&self) -> bool {
        // SAFETY: it takes nothing.
        unsafe { wglGetCurrentContext() == self.opengl }
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        // Without the window everything of its context is gone.
        if self.is_current() {
            // SAFETY: it was opened for this, and whatever used it is gone.
            let _ = unsafe { (self.functions.close)(self.door) };
        }
    }
}

/// The texture of this process, for both.
struct Bridge {
    desk: Rc<Desk>,
    texture: u32,
    object: *mut c_void,
    is_locked: bool,
}

impl Bridge {
    fn new(desk: Rc<Desk>, own: &ID3D11Texture2D) -> Result<Self> {
        let (register, door) = (desk.functions.register, desk.door);
        // SAFETY: the context is that of this thread. What is made here is taken away when this
        // is dropped, also if something below fails.
        unsafe {
            let mut bridge = Self {
                desk,
                texture: 0,
                object: null_mut(),
                is_locked: false,
            };
            glGenTextures(1, &raw mut bridge.texture);
            bridge.object = register(door, own.as_raw(), bridge.texture, GL_TEXTURE_2D, READ_ONLY);
            if bridge.object.is_null() {
                return Err(Error::from_thread());
            }
            Ok(bridge)
        }
    }

    /// Lets OpenGL have it, or takes it back.
    fn lock(&mut self, is_locked: bool) -> Result<()> {
        if self.is_locked == is_locked {
            return Ok(());
        }
        let change = if is_locked {
            self.desk.functions.lock
        } else {
            self.desk.functions.unlock
        };
        // SAFETY: the object belongs to the door, and it is not locked twice.
        unsafe { change(self.desk.door, 1, &raw mut self.object) }.ok()?;
        self.is_locked = is_locked;
        Ok(())
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if !self.desk.is_current() {
            // The window is gone, and everything of its context with it.
            return;
        }
        let _ = self.lock(false);
        // SAFETY: all of it was made for this and is used nowhere else afterwards.
        unsafe {
            if !self.object.is_null() {
                let _ = (self.desk.functions.unregister)(self.desk.door, self.object);
            }
            glDeleteTextures(1, &raw const self.texture);
        }
    }
}

/// Looks at pictures of one size.
pub(crate) struct CardView {
    /// Goes before the texture it is for.
    bridge: Bridge,
    /// Nothing but black before the first picture.
    has_picture: bool,
    own: ID3D11Texture2D,
    theirs: ID3D11Texture2D,
    turn: IDXGIKeyedMutex,
}

fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // SAFETY: the places live until the call returns.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            Some(&raw mut context),
        )?;
    }
    Ok((
        device.ok_or_else(Error::empty)?,
        context.ok_or_else(Error::empty)?,
    ))
}

impl CardView {
    pub(crate) fn open(place: &Place) -> std::result::Result<Self, Problem> {
        Self::look(place).map_err(|error| {
            tracing::info!(%error, "pictures of the graphics card cannot be had here");
            Problem::Failed
        })
    }

    fn look(place: &Place) -> Result<Self> {
        let desk = Desk::get()?;
        let device = &desk.device;
        let access = DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE;
        // SAFETY: the name lives until the call returns.
        let theirs: ID3D11Texture2D = unsafe {
            device
                .cast::<ID3D11Device1>()?
                .OpenSharedResourceByName(&shared_name(&place.name), access.0)?
        };
        let mut about = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the place lives until the call returns.
        unsafe { theirs.GetDesc(&raw mut about) };
        if Size::new(about.Width, about.Height) != place.size {
            return Err(Error::empty());
        }

        let about = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE)
                .0
                .cast_unsigned(),
            MiscFlags: 0,
            ..about
        };
        let mut own = None;
        // SAFETY: as above.
        unsafe { device.CreateTexture2D(&raw const about, None, Some(&raw mut own))? };
        let own = own.ok_or_else(Error::empty)?;
        Ok(Self {
            bridge: Bridge::new(desk, &own)?,
            has_picture: false,
            own,
            turn: theirs.cast()?,
            theirs,
        })
    }

    /// The texture with the newest picture, `None` before there is one.
    pub(crate) fn take(&mut self) -> std::result::Result<Option<u32>, Problem> {
        self.copy().map_err(|error| {
            tracing::info!(%error, "pictures of the graphics card are gone");
            Problem::Missing
        })?;
        Ok(self.has_picture.then_some(self.bridge.texture))
    }

    fn copy(&mut self) -> Result<()> {
        if take_turn(&self.turn, PATIENCE)? {
            let copied = self.bridge.lock(false).map(|()| {
                // SAFETY: both textures are of the same size and format, and it is our turn.
                unsafe {
                    self.bridge
                        .desk
                        .context
                        .CopyResource(&self.own, &self.theirs);
                };
            });
            // SAFETY: it is our turn.
            unsafe { self.turn.ReleaseSync(KEY)? };
            copied?;
            self.has_picture = true;
        }
        self.bridge.lock(true)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use windows::{
        Win32::{
            Graphics::{
                Gdi::GetDC,
                OpenGL::{
                    ChoosePixelFormat, GL_RGBA, GL_UNSIGNED_BYTE, PFD_DRAW_TO_WINDOW,
                    PFD_SUPPORT_OPENGL, PIXELFORMATDESCRIPTOR, SetPixelFormat, glBindTexture,
                    glGetTexImage, wglCreateContext, wglMakeCurrent,
                },
            },
            UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WINDOW_STYLE},
        },
        core::w,
    };

    use super::*;
    use crate::{MemoryPicture, Picture, Show, Way};

    /// A context on a window that nobody sees. `None` where there is no card.
    fn use_opengl() -> Option<()> {
        // SAFETY: everything they are given lives until they return. It is left to the end of
        // the thread.
        unsafe {
            let window = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                None,
                WINDOW_STYLE::default(),
                0,
                0,
                16,
                16,
                None,
                None,
                None,
                None,
            )
            .ok()?;
            let device = GetDC(Some(window));
            let about = PIXELFORMATDESCRIPTOR {
                nSize: u16::try_from(size_of::<PIXELFORMATDESCRIPTOR>()).ok()?,
                nVersion: 1,
                dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL,
                cColorBits: 32,
                ..Default::default()
            };
            let format = ChoosePixelFormat(device, &raw const about);
            SetPixelFormat(device, format, &raw const about).ok()?;
            let context = wglCreateContext(device).ok()?;
            wglMakeCurrent(device, context).ok()
        }
    }

    fn picture(size: Size, light: u8, blue: u8, red: u8) -> Arc<dyn Picture> {
        let mut picture = MemoryPicture::new(size);
        let planes = picture.planes_mut();
        planes.y.fill(light);
        planes.u.fill(blue);
        planes.v.fill(red);
        Arc::new(picture)
    }

    /// Red, green and blue of the first pixel, as OpenGL has it.
    fn colour(texture: u32, size: Size) -> [u8; 3] {
        let mut pixels = vec![0_u8; size.width as usize * size.height as usize * 4];
        // SAFETY: there is room for all pixels.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, texture);
            glGetTexImage(
                GL_TEXTURE_2D,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                pixels.as_mut_ptr().cast(),
            );
        }
        [pixels[0], pixels[1], pixels[2]]
    }

    #[test]
    fn opengl_has_the_newest_picture() {
        let mut show = Show::new(Way::Card);
        let whole = Size::new(1280, 720);
        // Red, as BT.601 writes it.
        let red = picture(whole, 81, 90, 240);
        let place = show.show(&red, 640).unwrap().unwrap();
        assert_eq!(place.size, Size::new(640, 360));
        if place.way == Way::Memory || use_opengl().is_none() || Functions::load().is_err() {
            return;
        }

        let mut view = CardView::open(&place).unwrap();
        let shown = colour(view.take().unwrap().unwrap(), place.size);
        assert!(
            shown[0] > 245 && shown[1] < 10 && shown[2] < 10,
            "{shown:?}"
        );

        for light in [235, 16] {
            assert_eq!(show.show(&picture(whole, light, 128, 128), 640), Ok(None));
        }
        let shown = colour(view.take().unwrap().unwrap(), place.size);
        assert!(shown.iter().all(|value| *value < 5), "{shown:?}");
        // It is there for as long as nothing newer is.
        assert_eq!(colour(view.take().unwrap().unwrap(), place.size), shown);
    }

    #[test]
    fn there_is_no_picture_before_the_first_one_was_copied() {
        let mut show = Show::new(Way::Card);
        let size = Size::new(320, 180);
        let place = show.show(&picture(size, 235, 128, 128), 320);
        let place = place.unwrap().unwrap();
        if place.way == Way::Memory || use_opengl().is_none() || Functions::load().is_err() {
            return;
        }
        let mut view = CardView::open(&place).unwrap();
        // Somebody else has the picture for too long.
        let other = CardView::open(&place).unwrap();
        assert!(take_turn(&other.turn, PATIENCE).unwrap());
        assert_eq!(view.take().unwrap(), None);

        // SAFETY: it has the turn.
        unsafe { other.turn.ReleaseSync(KEY) }.unwrap();
        let shown = colour(view.take().unwrap().unwrap(), size);
        assert!(shown.iter().all(|value| *value > 250), "{shown:?}");
    }

    #[test]
    fn what_is_shown_together_opens_the_card_once() {
        if use_opengl().is_none() || Functions::load().is_err() {
            return;
        }
        let first = Desk::get().unwrap();
        assert!(Rc::ptr_eq(&first, &Desk::get().unwrap()));
        drop(first);
        assert!(DESK.with_borrow(Weak::upgrade).is_none());
    }

    #[test]
    fn another_size_is_another_place() {
        let mut show = Show::new(Way::Card);
        let first = show.show(&picture(Size::new(320, 180), 16, 128, 128), 320);
        let second = show.show(&picture(Size::new(320, 240), 16, 128, 128), 320);

        let (first, second) = (first.unwrap().unwrap(), second.unwrap().unwrap());
        assert_eq!(second.size, Size::new(320, 240));
        assert_ne!(first.name, second.name);
    }
}
