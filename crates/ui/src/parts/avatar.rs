use dioxus::prelude::*;
use veyvox_protocol::Status;

use super::{person_gradient, picture::initial, picture_address, space_gradient};

/// Whose picture it is, which decides the colours where there is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Family {
    #[default]
    Person,
    Space,
}

/// A round picture of somebody or something, with a dot that says whether they are there.
#[component]
pub(crate) fn Avatar(
    picture: Option<String>,
    name: String,
    /// What the colours follow from.
    id: String,
    /// The colours they chose.
    color: Option<String>,
    size: u16,
    #[props(!optional, default)] status: Option<Status>,
    #[props(default)] family: Family,
    /// The colour of a band around the picture, which the dot cuts a hole into as well.
    #[props(default)]
    ring: Option<&'static str>,
) -> Element {
    let dot = Dot::of(size);
    let band = if ring.is_some() { RING } else { 0 };
    let outer = size + band * 2;
    let cutout = status.map_or_default(|_| dot.cutout(size, band));
    let around = ring.map_or_default(|color| format!("padding:{band}px;background-color:{color};"));
    let corner = dot.edge() + f32::from(band);
    let gradient = match family {
        Family::Person => person_gradient(&id, color.as_deref()),
        Family::Space => space_gradient(&id, color.as_deref()),
    };
    let letters = f32::from(size) * 0.4;
    rsx! {
        div {
            class: "relative inline-flex flex-shrink-0",
            // Whose it is stands beside it.
            "aria-hidden": "true",
            style: "width:{outer}px;height:{outer}px",
            div { class: "w-full h-full rounded-full", style: "{around}{cutout}",
                if let Some(picture) = picture {
                    img {
                        class: "w-full h-full rounded-full object-cover",
                        src: picture_address(&picture),
                        alt: "",
                    }
                } else {
                    div {
                        class: "avatar-fallback w-full h-full rounded-full flex items-center justify-center font-bold text-white",
                        style: "background:{gradient.css()};font-size:{letters.round()}px",
                        {initial(&name)}
                    }
                }
            }
            if let Some(status) = status {
                div {
                    class: "absolute rounded-full {status_class(status)}",
                    style: "width:{dot.width}px;height:{dot.width}px;bottom:{corner}px;right:{corner}px",
                }
            }
        }
    }
}

/// The colour of a status.
pub(crate) const fn status_class(status: Status) -> &'static str {
    match status {
        Status::Online => "bg-status-online",
        Status::Idle => "bg-status-idle",
        Status::Dnd => "bg-status-dnd",
        Status::Offline => "bg-status-offline",
    }
}

/// The key of its name.
pub(crate) const fn status_text(status: Status) -> &'static str {
    match status {
        Status::Online => "common:states.online",
        Status::Idle => "common:states.idle",
        Status::Dnd => "common:states.doNotDisturb",
        Status::Offline => "common:states.offline",
    }
}

/// How wide the band around a picture is, where it has one.
const RING: u16 = 4;

/// The dot in the corner of a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dot {
    width: f32,
    /// How much of the picture is cut away around it.
    gap: f32,
    /// How far its middle is from the edges.
    inset: f32,
}

impl Dot {
    fn of(size: u16) -> Self {
        let (width, gap, inset) = match size {
            0..=24 => (5.0, 2.0, 3.0),
            25..=48 => (6.0, 3.0, 4.0),
            _ => {
                let part = |share: f32| (f32::from(size) * share).round();
                (part(0.15), part(0.05), part(0.10))
            }
        };
        Self { width, gap, inset }
    }

    fn edge(self) -> f32 {
        self.inset - self.width / 2.0
    }

    /// A hole in the picture, so that whatever is behind shows around the dot.
    fn cutout(self, size: u16, band: u16) -> String {
        let middle = f32::from(size + band) - self.inset;
        let hole = self.width / 2.0 + self.gap;
        let edge = hole + 0.5;
        format!(
            "mask-image:radial-gradient(circle at {middle}px {middle}px, \
             transparent {hole}px, black {edge}px)"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_grows_with_the_picture() {
        assert_eq!(Dot::of(24).width, 5.0);
        assert_eq!(Dot::of(34).edge(), 1.0);
        assert_eq!(Dot::of(80).width, 12.0);
    }

    #[test]
    fn the_hole_is_where_the_dot_is() {
        assert_eq!(
            Dot::of(32).cutout(32, 0),
            "mask-image:radial-gradient(circle at 28px 28px, transparent 6px, black 6.5px)"
        );
        assert_eq!(
            Dot::of(96).cutout(96, RING),
            "mask-image:radial-gradient(circle at 90px 90px, transparent 12px, black 12.5px)"
        );
    }
}
