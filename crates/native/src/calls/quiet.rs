//! Calls without the devices of whoever sits at the computer, for scripts.

use veyvox_call::engine::{
    CaptureNews, Device, Devices, EngineNews, EngineOrder, Question, Setup, Shareable,
};
use veyvox_ui::EngineCall;

use super::Calls;

/// How large what is not captured claims to be.
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const THUMBNAIL: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAASCAIAAAC1qksFAAAEBklEQVR42g3NocqsQACA0ftgf9ggYpggYpggYpiwiGGCiGGCiGGCyIbhYxHDBBHDBIPBx7t7XuD8+4t5xUQxSYyISWPyGBlTxFQxKuYd08TomDamjzExQ8wUY2PmmE+Mi/nGbDE+Zo85Y0LMFXPHPDH//gQvQSRIBEKQCnKBFBSCSqAEb0Ej0IJW0AuMYBBMAiuYBR+BE3wFm8ALdsEpCIJLcAse8QsyXhlRRpIhMtKMPENmFBlVhsp4ZzQZOqPN6DNMxpAxZdiMOeOT4TK+GVuGz9gzzoyQcWXcGU/2CyQvSSRJJEKSSnKJlBSSSqIkb0kj0ZJW0kuMZJBMEiuZJR+Jk3wlm8RLdskpCZJLckse+QtKXiVRSVIiStKSvESWFCVViSp5lzQluqQt6UtMyVAyldiSueRT4kq+JVuJL9lLzpJQcpXcJU/5CxQvRaRIFEKRKnKFVBSKSqEUb0Wj0IpW0SuMYlBMCquYFR+FU3wVm8IrdsWpCIpLcSse9QtqXjVRTVIjatKavEbWFDVVjap51zQ1uqat6WtMzVAz1diaueZT42q+NVuNr9lrzppQc9XcNU/9CzQvTaRJNEKTanKN1BSaSqM0b02j0ZpW02uMZtBMGquZNR+N03w1m8Zrds2pCZpLc2se/Qs6Xh1RR9IhOtKOvEN2FB1Vh+p4dzQduqPt6DtMx9AxddiOuePT4Tq+HVuH79g7zo7QcXXcHU/3CwwvQ2RIDMKQGnKDNBSGyqAMb0Nj0IbW0BuMYTBMBmuYDR+DM3wNm8EbdsNpCIbLcBse8wtGXiPRSDIiRtKRfESOFCPViBp5jzQjeqQd6UfMyDAyjdiReeQz4ka+I9uIH9lHzpEwco3cI8/4CywvS2RJLMKSWnKLtBSWyqIsb0tj0ZbW0luMZbBMFmuZLR+Ls3wtm8VbdstpCZbLclse+wsWXgvRQrIgFtKFfEEuFAvVglp4LzQLeqFd6BfMwrAwLdiFeeGz4Ba+C9uCX9gXzoWwcC3cC8/yCxwvR+RIHMKROnKHdBSOyqEcb0fj0I7W0TuMY3BMDuuYHR+Hc3wdm8M7dsfpCI7LcTse9wtWXivRSrIiVtKVfEWuFCvVilp5rzQreqVd6VfMyrAyrdiVeeWz4la+K9uKX9lXzpWwcq3cK8/6CzwvT+RJPMKTenKP9BSeyqM8b0/j0Z7W03uMZ/BMHuuZPR+P83w9m8d7ds/pCZ7Lc3se/wsOXgfRQXIgDtKD/EAeFAfVgTp4HzQH+qA96A/MwXAwHdiD+eBz4A6+B9uBP9gPzoNwcB3cB8/xCwKvQBRIAiKQBvKADBSBKqAC70AT0IE20AdMYAhMARuYA5+AC3wDW8AH9sAZCIErcAeewH8xDXRuUkTliAAAAABJRU5ErkJggg==";

impl Calls {
    /// What is left of an order for a script: nothing is heard or played, and neither the
    /// camera nor a screen is seen. The app is told that all of it works.
    pub(super) fn quiet(&self, order: EngineOrder) -> Option<EngineOrder> {
        if !self.is_quiet {
            return Some(order);
        }
        match order {
            EngineOrder::Setup(setup) => Some(EngineOrder::Setup(self.pretend(*setup))),
            EngineOrder::Play(playing) => {
                self.say(EngineNews::Played {
                    id: playing.id,
                    was_heard: true,
                });
                None
            }
            EngineOrder::Question(Question::Devices) => {
                self.say(EngineNews::Devices(devices()));
                None
            }
            EngineOrder::Question(Question::Shareables) => {
                self.say(EngineNews::Shareables(shareables()));
                None
            }
            order => Some(order),
        }
    }

    fn say(&self, news: EngineNews) {
        if self.tell.try_send(EngineCall::Said(news)).is_err() {
            tracing::warn!("nobody hears what is pretended");
        }
    }

    fn pretend(&self, wanted: Setup) -> Box<Setup> {
        let speakers = wanted.speakers.clone().map(|mut speakers| {
            speakers.volume = 0;
            speakers
        });
        let old = self.pretended.replace(wanted.clone());
        let turn = wanted.microphone.map(|it| it.turn);
        if let Some(turn) = turn.filter(|_| turn != old.microphone.map(|it| it.turn)) {
            self.say(EngineNews::Capture(CaptureNews::MicrophoneOpened { turn }));
        }
        let turn = wanted.camera.map(|it| it.turn);
        if let Some(turn) = turn.filter(|_| turn != old.camera.map(|it| it.turn)) {
            self.say(EngineNews::Capture(CaptureNews::CameraOpened {
                turn,
                width: WIDTH,
                height: HEIGHT,
            }));
        }
        let turn = wanted.screen.map(|it| it.turn);
        if let Some(turn) = turn.filter(|_| turn != old.screen.map(|it| it.turn)) {
            self.say(EngineNews::Capture(CaptureNews::ScreenOpened {
                turn,
                width: WIDTH,
                height: HEIGHT,
            }));
        }
        Box::new(Setup {
            speakers,
            ..Setup::default()
        })
    }
}

fn devices() -> Devices {
    let named = |names: [&str; 2]| {
        let device = |name: &str| Device {
            id: name.to_owned(),
            name: name.to_owned(),
        };
        names.map(device).to_vec()
    };
    Devices {
        microphones: named(["Desk microphone", "Headset"]),
        default_microphone: Some("Headset".to_owned()),
        speakers: named(["Loudspeakers", "Headset"]),
        cameras: named(["Webcam", "Capture card"]),
        shares_screen: Some(true),
        system_asks: false,
        makes_sdr: Some(true),
        ..Devices::default()
    }
}

fn shareables() -> Vec<Shareable> {
    let shareable = |id: &str, name: &str, is_screen| Shareable {
        id: id.to_owned(),
        name: name.to_owned(),
        is_screen,
        thumbnail: Some(THUMBNAIL.to_owned()),
        icon: None,
    };
    vec![
        shareable("screen:1", "", true),
        shareable("screen:2", "", true),
        shareable("window:1", "Notes", false),
        shareable(
            "window:2",
            "A window with a very long title that has no room",
            false,
        ),
    ]
}
