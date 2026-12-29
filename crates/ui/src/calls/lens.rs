//! Which camera films, where there are several.

use dioxus::prelude::*;
use veyvox_call::engine::{Device, Side};

use super::use_phone;

/// The one after the one that was chosen, `None` if there is no other. Without a choice it is
/// the first.
fn next_of(cameras: &[Device], chosen: Option<&str>) -> Option<String> {
    if cameras.len() < 2 {
        return None;
    }
    let now = cameras.iter().position(|it| Some(&*it.id) == chosen);
    let next = cameras.get(now.unwrap_or(0) + 1).or(cameras.first())?;
    Some(next.id.clone())
}

/// Whether the own camera is shown as a mirror does: what is behind a phone is not.
pub(crate) fn is_mirrored(camera: Option<&str>) -> bool {
    camera.and_then(Side::of) != Some(Side::Back)
}

/// The camera that would film next, if there is another one. The engine is asked which there
/// are, also once one was opened: only then a browser says all of them.
pub(crate) fn use_next_camera(is_open: bool) -> Option<String> {
    let phone = use_phone();
    use_effect(use_reactive!(|is_open| {
        let _ = is_open;
        phone.ask_for_devices();
    }));
    use_memo(move || {
        let session = phone.session();
        let session = session.read();
        let chosen = session.settings().camera.as_deref();
        next_of(&phone.devices().read().cameras, chosen)
    })()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn cameras(ids: &[&str]) -> Vec<Device> {
        let named = |id: &&str| Device {
            id: (*id).to_owned(),
            name: String::new(),
        };
        ids.iter().map(named).collect()
    }

    #[rstest]
    #[case::the_only_one(&["a"], None, None)]
    #[case::nothing_chosen(&["a", "b", "c"], None, Some("b"))]
    #[case::one_after_the_other(&["a", "b", "c"], Some("b"), Some("c"))]
    #[case::round_again(&["a", "b", "c"], Some("c"), Some("a"))]
    #[case::one_that_is_gone(&["a", "b"], Some("x"), Some("b"))]
    #[case::the_other_side(&["user", "environment"], Some("environment"), Some("user"))]
    fn cameras_come_in_turn(
        #[case] ids: &[&str],
        #[case] chosen: Option<&str>,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(next_of(&cameras(ids), chosen).as_deref(), expected);
    }

    #[test]
    fn only_what_is_behind_a_phone_is_no_mirror() {
        assert!(is_mirrored(None));
        assert!(is_mirrored(Some("user")));
        assert!(is_mirrored(Some("some camera")));
        assert!(!is_mirrored(Some("environment")));
    }
}
