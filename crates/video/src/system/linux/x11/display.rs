//! A connection to the X server.

use x11rb::{
    connection::{Connection as _, RequestConnection as _},
    errors::ConnectError,
    protocol::{
        composite::{self, ConnectionExt as _, Redirect},
        damage::{self, ConnectionExt as _},
        randr::{self, ConnectionExt as _},
        shm::{self, ConnectionExt as _},
        xfixes::{self, ConnectionExt as _},
        xproto::{
            Atom, AtomEnum, ConnectionExt as _, ImageOrder, Pixmap, Screen, Visualid, Window,
        },
    },
    rust_connection::RustConnection,
};

use super::Result;
use crate::{
    Size,
    pixels::{BYTES, Order},
};

x11rb::atom_manager! {
    /// The names this uses.
    pub(super) Atoms: AtomsCookie {
        _NET_CLIENT_LIST,
        _NET_CLIENT_LIST_STACKING,
        _NET_WM_ICON,
        _NET_WM_NAME,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK,
        UTF8_STRING,
    }
}

/// What the server can do beyond the least.
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each can be missing on its own"
)]
pub(super) struct Abilities {
    /// Says when something changed.
    pub(super) damage: bool,
    /// Shows the pointer.
    pub(super) cursor: bool,
    /// Has the whole of a window that is behind others.
    pub(super) composite: bool,
    /// Knows which screens there are.
    pub(super) monitors: bool,
    /// Writes pictures to memory that both have.
    pub(super) shared: bool,
}

pub(super) struct Display {
    pub(super) connection: RustConnection,
    pub(super) atoms: Atoms,
    pub(super) can: Abilities,
    screen: usize,
}

/// A part of something that is drawn to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Area {
    pub(super) x: i16,
    pub(super) y: i16,
    pub(super) width: u16,
    pub(super) height: u16,
}

impl Area {
    pub(super) fn size(self) -> Size {
        Size::new(self.width.into(), self.height.into())
    }
}

impl Display {
    pub(super) fn open() -> std::result::Result<Self, ConnectError> {
        let (connection, screen) = RustConnection::connect(None)?;
        let ready = Atoms::new(&connection)
            .map_err(Into::into)
            .and_then(|asked| Ok((asked.reply()?, Abilities::of(&connection)?)));
        let (atoms, can) = ready.map_err(|error: x11rb::errors::ReplyOrIdError| {
            tracing::warn!(%error, "the X server does not answer");
            ConnectError::UnknownError
        })?;
        Ok(Self {
            connection,
            atoms,
            can,
            screen,
        })
    }

    fn screen(&self) -> &Screen {
        &self.connection.setup().roots[self.screen]
    }

    /// The window that all others are on.
    pub(super) fn root(&self) -> Window {
        self.screen().root
    }

    pub(super) fn root_visual(&self) -> Visualid {
        self.screen().root_visual
    }

    /// Where the colours are in what is drawn with a visual. `None` if a pixel is not four
    /// bytes with one for each colour.
    pub(super) fn order(&self, visual: Visualid) -> Option<Order> {
        let setup = self.connection.setup();
        let (depth, visual) = self
            .screen()
            .allowed_depths
            .iter()
            .flat_map(|depth| depth.visuals.iter().map(|visual| (depth.depth, visual)))
            .find(|(_, one)| one.visual_id == visual)?;
        let format = setup.pixmap_formats.iter().find(|one| one.depth == depth)?;
        if usize::from(format.bits_per_pixel) != BYTES * 8 {
            return None;
        }
        let is_reversed = setup.image_byte_order == ImageOrder::MSB_FIRST;
        order(
            [visual.red_mask, visual.green_mask, visual.blue_mask],
            is_reversed,
        )
    }

    /// Up to so many numbers that belong to a window. Nothing if it does not have them.
    pub(super) fn numbers(&self, window: Window, name: Atom, most: u32) -> Vec<u32> {
        let asked = self
            .connection
            .get_property(false, window, name, AtomEnum::ANY, 0, most);
        asked
            .ok()
            .and_then(|asked| asked.reply().ok())
            .and_then(|reply| Some(reply.value32()?.collect()))
            .unwrap_or_default()
    }

    /// All there is of a window, also what is behind others, for as long as it has this size.
    pub(super) fn whole(&self, window: Window) -> Result<Pixmap> {
        let connection = &self.connection;
        connection
            .composite_redirect_window(window, Redirect::AUTOMATIC)?
            .check()?;
        self.whole_again(window)
    }

    /// The same after it became another size.
    pub(super) fn whole_again(&self, window: Window) -> Result<Pixmap> {
        let pixmap = self.connection.generate_id()?;
        let named = self
            .connection
            .composite_name_window_pixmap(window, pixmap)?;
        named.check()?;
        Ok(pixmap)
    }
}

/// `None` if the colours are not a whole byte each, or do not come first.
fn order(masks: [u32; 3], is_reversed: bool) -> Option<Order> {
    let place = |mask: u32| {
        let place = mask.trailing_zeros() / u8::BITS;
        let is_byte = mask.checked_shr(place * u8::BITS) == Some(u8::MAX.into());
        is_byte.then_some(if is_reversed { 3 - place } else { place })
    };
    match masks.map(place) {
        [Some(2), Some(1), Some(0)] => Some(Order::Bgrx),
        [Some(0), Some(1), Some(2)] => Some(Order::Rgbx),
        _ => None,
    }
}

impl Abilities {
    /// A server only does what was asked for with the version that is known.
    fn of(connection: &RustConnection) -> Result<Self> {
        let has = |name| {
            Ok::<_, x11rb::errors::ReplyOrIdError>(
                connection.extension_information(name)?.is_some(),
            )
        };
        let cursor = has(xfixes::X11_EXTENSION_NAME)?
            && connection.xfixes_query_version(4, 0)?.reply().is_ok();
        let damage = has(damage::X11_EXTENSION_NAME)?
            && connection.damage_query_version(1, 1)?.reply().is_ok();
        let composite = has(composite::X11_EXTENSION_NAME)?
            && connection
                .composite_query_version(0, 4)?
                .reply()
                .is_ok_and(|has| (has.major_version, has.minor_version) >= (0, 2));
        let monitors = has(randr::X11_EXTENSION_NAME)?
            && connection
                .randr_query_version(1, 5)?
                .reply()
                .is_ok_and(|has| (has.major_version, has.minor_version) >= (1, 5));
        let shared = has(shm::X11_EXTENSION_NAME)?
            && connection
                .shm_query_version()?
                .reply()
                .is_ok_and(|has| (has.major_version, has.minor_version) >= (1, 2));
        Ok(Self {
            damage,
            cursor,
            composite,
            monitors,
            shared,
        })
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::usual([0xff_0000, 0xff00, 0xff], false, Some(Order::Bgrx))]
    #[case::of_another_computer([0xff_0000, 0xff00, 0xff], true, None)]
    #[case::red_first([0xff, 0xff00, 0xff_0000], false, Some(Order::Rgbx))]
    #[case::more_than_a_byte([0x3ff0_0000, 0xf_fc00, 0x3ff], false, None)]
    #[case::less_than_a_byte([0xf800, 0x7e0, 0x1f], false, None)]
    #[case::none([0, 0, 0], false, None)]
    fn the_masks_say_where_the_colours_are(
        #[case] masks: [u32; 3],
        #[case] is_reversed: bool,
        #[case] expected: Option<Order>,
    ) {
        assert_eq!(order(masks, is_reversed), expected);
    }
}
