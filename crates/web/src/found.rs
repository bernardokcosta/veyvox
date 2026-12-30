//! What a browser says about devices, as the rules of a call know it.

use veyvox_call::engine::{Device, Devices, Problem, Side};

/// Browsers based on Chromium list these beside the devices they stand for: the one of the
/// system, and the one it uses for calls.
const STAND_INS: [&str; 2] = ["default", "communications"];

/// A device as the browser lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Found {
    /// Such as `audioinput`.
    pub(crate) kind: String,
    /// Nothing before somebody allowed one of its kind.
    pub(crate) id: String,
    pub(crate) name: String,
    /// The same for everything in one case, such as a headset.
    pub(crate) group: String,
}

/// Whether somebody chooses a camera by the side it is on.
pub(crate) fn has_sides(agent: &str, fingers: i32) -> bool {
    let is_phone = ["Android", "iPhone", "iPad", "iPod"]
        .iter()
        .any(|name| agent.contains(name));
    // An iPad says that it is a Mac.
    is_phone || agent.contains("Macintosh") && fingers > 1
}

/// Puts them where they can be chosen.
pub(crate) fn sorted(found: &[Found], has_sides: bool) -> Devices {
    let stand_in = found
        .iter()
        .find(|it| it.kind == "audioinput" && it.id == STAND_INS[0]);
    let default_microphone = stand_in.and_then(|stand_in| {
        // Several microphones can be in one group, and then the name tells them apart.
        let is_it = |it: &&Found| {
            it.kind == stand_in.kind && !is_stand_in(it) && it.group == stand_in.group
        };
        let named = |it: &&Found| stand_in.name.ends_with(&it.name);
        let mut of_group = found.iter().filter(is_it);
        let first = of_group.clone().next();
        of_group.find(named).or(first).map(|it| it.id.clone())
    });

    let of_kind = |kind: &str| {
        let fitting = found
            .iter()
            .filter(|it| it.kind == kind && !it.id.is_empty() && !is_stand_in(it));
        fitting
            .map(|it| Device {
                id: it.id.clone(),
                name: it.name.clone(),
            })
            .collect()
    };
    let mut cameras: Vec<Device> = of_kind("videoinput");
    if has_sides {
        // Before somebody allows one, nothing says how many there are.
        let sides = if cameras.len() == 1 {
            &[Side::Front][..]
        } else {
            &[Side::Front, Side::Back]
        };
        let named = |side: &Side| Device {
            id: side.id().to_owned(),
            name: String::new(),
        };
        cameras = sides.iter().map(named).collect();
    }
    Devices {
        microphones: of_kind("audioinput"),
        default_microphone,
        speakers: of_kind("audiooutput"),
        cameras,
        shares_screen: None,
        system_asks: true,
        makes_sdr: Some(false),
        ..Devices::default()
    }
}

fn is_stand_in(found: &Found) -> bool {
    STAND_INS.contains(&found.id.as_str())
}

/// The main lens of a side. Android numbers them with that one first, while the side alone may
/// open the ultra-wide or the telephoto. `None` where they are named in another way.
pub(crate) fn main_lens(found: &[Found], side: Side) -> Option<&str> {
    let end = match side {
        Side::Front => ", facing front",
        Side::Back => ", facing back",
    };
    let lenses = found.iter().filter(|it| it.kind == "videoinput");
    let numbered = lenses.filter_map(|it| {
        let name = it.name.to_ascii_lowercase();
        let (front, _) = name.split_once(end)?;
        let number: u32 = front.rsplit(' ').next()?.parse().ok()?;
        name.starts_with("camera")
            .then_some((number, it.id.as_str()))
    });
    numbered.min().map(|(_, id)| id)
}

/// What the name of an error of a browser means.
pub(crate) fn problem_named(name: &str) -> Problem {
    match name {
        "NotAllowedError" | "SecurityError" => Problem::Denied,
        "NotFoundError" | "OverconstrainedError" | "DevicesNotFoundError" => Problem::Missing,
        "NotReadableError" | "TrackStartError" => Problem::Busy,
        _ => Problem::Failed,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn found(kind: &str, id: &str, name: &str, group: &str) -> Found {
        Found {
            kind: kind.to_owned(),
            id: id.to_owned(),
            name: name.to_owned(),
            group: group.to_owned(),
        }
    }

    #[test]
    fn a_stand_in_is_no_device_but_says_which_one_the_system_uses() {
        let devices = sorted(
            &[
                found("audioinput", "default", "Default - Desk", "2"),
                found(
                    "audioinput",
                    "communications",
                    "Communications - Headset",
                    "1",
                ),
                found("audioinput", "a", "Headset", "1"),
                found("audioinput", "b", "Desk", "2"),
                found("audiooutput", "default", "Default - Speakers", "3"),
                found("audiooutput", "c", "Speakers", "3"),
                found("videoinput", "d", "Camera", "4"),
            ],
            false,
        );

        let ids = |devices: &[Device]| devices.iter().map(|it| it.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&devices.microphones), ["a", "b"]);
        assert_eq!(devices.default_microphone.as_deref(), Some("b"));
        assert_eq!(ids(&devices.speakers), ["c"]);
        assert_eq!(ids(&devices.cameras), ["d"]);
    }

    #[test]
    fn microphones_of_one_group_are_told_apart_by_their_names() {
        let devices = sorted(
            &[
                found("audioinput", "default", "Default - Line 2", "1"),
                found("audioinput", "a", "Line 1", "1"),
                found("audioinput", "b", "Line 2", "1"),
            ],
            false,
        );

        assert_eq!(devices.default_microphone.as_deref(), Some("b"));
    }

    #[rstest]
    #[case::android("Mozilla/5.0 (Linux; Android 10; K) Chrome/140.0", 5, true)]
    #[case::ipad(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Safari/605.1.15",
        5,
        true
    )]
    #[case::mac(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Safari/605.1.15",
        0,
        false
    )]
    #[case::touched_computer("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/140.0", 10, false)]
    fn phones_have_cameras_on_two_sides(
        #[case] agent: &str,
        #[case] fingers: i32,
        #[case] expected: bool,
    ) {
        assert_eq!(has_sides(agent, fingers), expected);
    }

    #[test]
    fn a_phone_offers_sides_and_not_lenses() {
        let lens = |id| found("videoinput", id, id, "");
        let sides = |found: &[Found]| {
            let cameras = sorted(found, true).cameras.into_iter();
            cameras.map(|it| it.id).collect::<Vec<_>>()
        };

        assert_eq!(
            sides(&[lens("a"), lens("b"), lens("c")]),
            ["user", "environment"]
        );
        assert_eq!(sides(&[lens("a")]), ["user"]);
        assert_eq!(sides(&[]), ["user", "environment"]);
    }

    #[test]
    fn before_somebody_allows_it_there_is_nothing_to_choose() {
        let devices = sorted(
            &[
                found("audioinput", "", "", ""),
                found("videoinput", "", "", ""),
            ],
            false,
        );

        assert!(devices.microphones.is_empty() && devices.cameras.is_empty());
        assert!(devices.system_asks);
    }

    #[test]
    fn the_main_lens_of_a_phone_is_the_first_of_its_side() {
        let phone = [
            found("videoinput", "wide", "camera2 2, facing back", ""),
            found("videoinput", "front", "camera2 1, facing front", ""),
            found("videoinput", "main", "camera2 0, facing back", ""),
        ];

        assert_eq!(main_lens(&phone, Side::Back), Some("main"));
        assert_eq!(main_lens(&phone, Side::Front), Some("front"));
        let desk = [found("videoinput", "a", "Webcam", "")];
        assert_eq!(main_lens(&desk, Side::Back), None);
    }

    #[rstest]
    #[case("NotAllowedError", Problem::Denied)]
    #[case("OverconstrainedError", Problem::Missing)]
    #[case("NotReadableError", Problem::Busy)]
    #[case("", Problem::Failed)]
    fn errors_are_known_by_their_names(#[case] name: &str, #[case] problem: Problem) {
        assert_eq!(problem_named(name), problem);
    }
}
