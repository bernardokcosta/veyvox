#![expect(
    clippy::used_underscore_binding,
    reason = "the macro for methods that are called through D-Bus names all of them"
)]

use zbus::{interface, zvariant::ObjectPath};

use super::MENU;
use crate::{identity::Identity, pictures::symbol, tray::Hear};

/// The sizes that panels usually have.
const SIZES: [u32; 4] = [22, 24, 32, 48];

/// Width, height, and for each pixel how opaque it is, red, green and blue.
type Pixels = (i32, i32, Vec<u8>);

/// The icon.
pub(super) struct Item {
    id: String,
    name: String,
    pixels: Vec<Pixels>,
    hear: Hear,
}

impl Item {
    pub(super) fn new(identity: &Identity, hear: Hear) -> Self {
        let pixels = SIZES.map(|size| {
            let mut pixels = symbol(size).pixels;
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.rotate_right(1);
            }
            let size = size.cast_signed();
            (size, size, pixels)
        });
        Self {
            id: identity.id.clone(),
            name: identity.name.clone(),
            pixels: pixels.into(),
            hear,
        }
    }
}

#[expect(
    clippy::unused_self,
    reason = "methods called through D-Bus look like this"
)]
#[interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &'static str {
        "Communications"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        &self.id
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        &self.name
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> &[Pixels] {
        &self.pixels
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (&str, Vec<Pixels>, &str, &str) {
        ("", Vec::new(), &self.name, "")
    }

    /// A click does something else than opening the menu.
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU)
    }

    fn activate(&self, _x: i32, _y: i32) {
        (self.hear)(None);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}
}
