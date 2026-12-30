//! What is plugged in and taken out while somebody uses the app.

use std::{collections::BTreeMap, time::Duration};

use veyvox_call::{
    engine::{Device, Devices},
    settings::CallSettings,
};

/// Headsets without a cable come and go a few times before they stay.
const TOLD_AGAIN_AFTER: Duration = Duration::from_secs(30);

/// Which new microphones somebody heard of.
#[derive(Debug, Default)]
pub(super) struct Plugged {
    told: BTreeMap<String, Duration>,
    is_in_call: bool,
}

impl Plugged {
    /// Whether a call begins just now.
    pub(super) const fn begins(&mut self, is_in_call: bool) -> bool {
        let was_in_call = self.is_in_call;
        self.is_in_call = is_in_call;
        is_in_call && !was_in_call
    }

    /// The name of a microphone that was not there before, if it is worth telling. It can be
    /// empty.
    pub(super) fn new_microphone(
        &mut self,
        before: &Devices,
        after: &Devices,
        now: Duration,
    ) -> Option<String> {
        self.told.retain(|_, at| now < *at + TOLD_AGAIN_AFTER);
        // Nobody knew what there is, or a browser did not say it before it was allowed to.
        if before.microphones.iter().all(|it| it.id.is_empty()) {
            return None;
        }

        let is_new = |device: &&Device| {
            !device.id.is_empty() && !before.microphones.iter().any(|it| it.id == device.id)
        };
        let mut name = None;
        for device in after.microphones.iter().filter(is_new) {
            if self.told.insert(device.id.clone(), now).is_none() {
                name.get_or_insert_with(|| device.name.clone());
            }
        }
        name
    }
}

/// Goes back to what the system uses where the choice is gone. Says whether that was so for
/// the speakers.
pub(super) fn forget_what_is_gone(settings: &mut CallSettings, there: &Devices) -> bool {
    let forget = |choice: &mut Option<String>, there: &[Device]| {
        // A list without any ids is one that a browser does not want to tell.
        let is_told = there.iter().any(|it| !it.id.is_empty());
        let is_gone = choice
            .as_ref()
            .is_some_and(|id| !there.iter().any(|it| it.id == *id));
        if is_told && is_gone {
            *choice = None;
        }
        is_told && is_gone
    };
    forget(&mut settings.camera, &there.cameras);
    forget(&mut settings.speakers, &there.speakers)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const NOW: Duration = Duration::from_secs(100);

    fn devices(ids: &[&str]) -> Vec<Device> {
        let device = |id: &&str| Device {
            id: (*id).to_owned(),
            name: format!("The {id}"),
        };
        ids.iter().map(device).collect()
    }

    fn microphones(ids: &[&str]) -> Devices {
        Devices {
            microphones: devices(ids),
            ..Devices::default()
        }
    }

    #[rstest]
    #[case::one_more(&["a"], &["a", "b"], Some("The b"))]
    #[case::instead_of_another(&["a"], &["b"], Some("The b"))]
    #[case::one_less(&["a", "b"], &["a"], None)]
    #[case::the_first_list(&[], &["a"], None)]
    #[case::before_a_browser_tells(&[""], &["a"], None)]
    fn somebody_hears_of_a_new_microphone(
        #[case] before: &[&str],
        #[case] after: &[&str],
        #[case] told: Option<&str>,
    ) {
        let mut plugged = Plugged::default();

        let new = plugged.new_microphone(&microphones(before), &microphones(after), NOW);

        assert_eq!(new.as_deref(), told);
    }

    #[test]
    fn a_call_begins_once() {
        let mut plugged = Plugged::default();
        let begins = [false, true, true, false, true].map(|is_in_call| plugged.begins(is_in_call));
        assert_eq!(begins, [false, true, false, false, true]);
    }

    #[test]
    fn one_that_comes_and_goes_is_told_once_in_a_while() {
        let (without, with) = (microphones(&["a"]), microphones(&["a", "b"]));
        let mut plugged = Plugged::default();
        let mut comes = |now| plugged.new_microphone(&without, &with, now).is_some();

        assert!(comes(NOW));
        assert!(!comes(NOW + Duration::from_secs(1)));
        assert!(comes(NOW + Duration::from_secs(60)));
    }

    #[test]
    fn a_choice_that_is_gone_is_the_one_of_the_system() {
        let chosen = CallSettings {
            speakers: Some("a".to_owned()),
            camera: Some("a".to_owned()),
            ..CallSettings::default()
        };
        let there = Devices {
            speakers: devices(&["b"]),
            ..Devices::default()
        };

        let mut settings = chosen.clone();
        assert!(forget_what_is_gone(&mut settings, &there));
        assert_eq!(settings.speakers, None);
        // Nobody knows which cameras there are.
        assert_eq!(settings.camera, chosen.camera);

        let mut forgotten = chosen;
        assert!(!forget_what_is_gone(&mut forgotten, &Devices::default()));
    }
}
