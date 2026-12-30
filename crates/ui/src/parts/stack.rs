use std::f32::consts::{FRAC_PI_2, TAU};

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::UserId;
use veyvox_protocol::User;

use super::{Avatar, Icon, picture_address, shapes};

/// More people than this are a number.
const PLACES: usize = 4;
/// Around every picture, in the colour of what is behind.
const BORDER: u16 = 2;

/// What is needed to show somebody's picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Face {
    pub(crate) id: UserId,
    pub(crate) name: String,
    pub(crate) picture: Option<String>,
    pub(crate) color: Option<String>,
}

impl From<&User> for Face {
    fn from(person: &User) -> Self {
        Self {
            id: person.id,
            name: person.shown_name().to_owned(),
            picture: person.avatar.clone(),
            color: person.avatar_color.clone(),
        }
    }
}

impl Face {
    /// Those of the people who are known.
    pub(crate) fn of(world: &World, people: impl IntoIterator<Item = UserId>) -> Vec<Self> {
        people
            .into_iter()
            .filter_map(|id| world.person(id))
            .map(Self::from)
            .collect()
    }
}

/// The picture of a group: the one it was given, or those of the people in it.
#[component]
pub(crate) fn AvatarStack(faces: Vec<Face>, picture: Option<String>, size: u16) -> Element {
    if let Some(picture) = picture {
        return rsx! {
            div {
                class: "relative flex-shrink-0 rounded-full overflow-hidden",
                style: "width:{size}px;height:{size}px",
                img {
                    class: "w-full h-full rounded-full object-cover",
                    src: picture_address(&picture),
                    alt: "",
                }
            }
        };
    }
    let layout = Layout::of(faces.len(), size);
    let more = faces.len().saturating_sub(layout.faces.len());
    rsx! {
        div {
            class: "relative flex-shrink-0",
            style: "width:{size}px;height:{size}px",
            if faces.is_empty() {
                div { class: "absolute inset-0 rounded-full bg-surface-input border-2 border-surface-channel" }
            }
            for (face , tile) in faces.iter().zip(&layout.faces) {
                div {
                    key: "{face.id}",
                    class: "absolute rounded-full overflow-hidden border-2 flex items-center justify-center",
                    class: if faces.len() == 1 { "border-transparent" } else { "border-surface-channel" },
                    style: tile.css(layout.tile),
                    Avatar {
                        picture: face.picture.clone(),
                        name: face.name.clone(),
                        id: face.id.to_string(),
                        color: face.color.clone(),
                        size: layout.tile - 2 * BORDER,
                    }
                }
            }
            if let Some(tile) = layout.rest {
                div {
                    class: "absolute rounded-full bg-surface-input border-2 border-surface-channel flex items-center justify-center text-txt-secondary font-semibold leading-none",
                    style: "{tile.css(layout.tile)};font-size:{layout.rest_font()}px",
                    "+{more}"
                }
            }
            if faces.len() <= 1 {
                div {
                    class: "absolute rounded-full bg-surface-elevated border-2 border-surface-channel flex items-center justify-center text-txt-secondary z-10",
                    style: "width:12px;height:12px;right:-2px;bottom:-2px",
                    Icon { shape: shapes::GROUP, size: 8 }
                }
            }
        }
    }
}

/// Where the pictures are.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Layout {
    /// How large each is.
    tile: u16,
    faces: Vec<Tile>,
    /// Where it says how many more there are.
    rest: Option<Tile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tile {
    left: i32,
    top: i32,
    /// Whichever is higher covers its neighbours.
    layer: usize,
}

impl Tile {
    fn css(self, size: u16) -> String {
        let Self { left, top, layer } = self;
        format!("left:{left}px;top:{top}px;width:{size}px;height:{size}px;z-index:{layer}")
    }
}

impl Layout {
    fn of(people: usize, size: u16) -> Self {
        let part = |share: f32| rounded(f32::from(size) * share);
        match people {
            0 | 1 => Self {
                tile: size,
                faces: vec![
                    Tile {
                        left: 0,
                        top: 0,
                        layer: 0
                    };
                    people
                ],
                rest: None,
            },
            2 => Self {
                tile: part(0.7).try_into().unwrap_or(size),
                faces: vec![
                    Tile {
                        left: 0,
                        top: 0,
                        layer: 2,
                    },
                    Tile {
                        left: part(0.3),
                        top: part(0.3),
                        layer: 1,
                    },
                ],
                rest: None,
            },
            3 => Self::around(3, size, part(0.62)),
            _ => {
                let mut layout = Self::around(PLACES, size, part(0.58));
                if people > PLACES {
                    // The lowest one, so that it reads as more behind the others.
                    let lowest = layout.faces.remove(PLACES / 2);
                    layout.rest = Some(Tile {
                        layer: PLACES + 1,
                        ..lowest
                    });
                }
                layout
            }
        }
    }

    /// In a circle, from the top.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a handful of places, some pixels"
    )]
    fn around(places: usize, size: u16, tile: i32) -> Self {
        let middle = f32::from(size) / 2.0;
        let radius = middle - tile as f32 / 2.0;
        let place = |index: usize| {
            let angle = TAU * index as f32 / places as f32 - FRAC_PI_2;
            Tile {
                left: rounded(radius.mul_add(angle.cos(), radius)),
                top: rounded(radius.mul_add(angle.sin(), radius)),
                layer: places - index,
            }
        };
        Self {
            tile: tile.try_into().unwrap_or(size),
            faces: (0..places).map(place).collect(),
            rest: None,
        }
    }

    fn rest_font(&self) -> i32 {
        rounded(f32::from(self.tile) * 0.42).max(9)
    }
}

/// To the next pixel, and up from the middle as in a browser.
#[expect(clippy::cast_possible_truncation, reason = "sizes of pictures")]
fn rounded(pixels: f32) -> i32 {
    // The cosine of a right angle is not quite nothing.
    ((pixels * 1000.0).round() / 1000.0 + 0.5).floor() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(layout: &Layout) -> Vec<(i32, i32)> {
        layout.faces.iter().map(|it| (it.left, it.top)).collect()
    }

    // The numbers of the next three are those of the web client.
    #[test]
    fn two_overlap() {
        let layout = Layout::of(2, 32);
        assert_eq!(layout.tile, 22);
        assert_eq!(places(&layout), [(0, 0), (10, 10)]);
    }

    #[test]
    fn three_are_a_triangle() {
        let layout = Layout::of(3, 32);
        assert_eq!(layout.tile, 20);
        assert_eq!(places(&layout), [(6, 0), (11, 9), (1, 9)]);
    }

    #[test]
    fn more_than_four_are_three_and_a_number() {
        let layout = Layout::of(6, 32);
        assert_eq!(layout.tile, 19);
        assert_eq!(places(&layout), [(7, 0), (13, 7), (0, 7)]);
        assert_eq!(
            layout.rest,
            Some(Tile {
                left: 7,
                top: 13,
                layer: 5
            })
        );
    }

    #[test]
    fn one_fills_the_place() {
        assert_eq!(Layout::of(1, 40).tile, 40);
        assert_eq!(Layout::of(0, 40).faces, []);
    }
}
