//! The camera of this client.

use std::time::Duration;

use veyvox_protocol::media::Source;

use super::{Action, Choice, Notice, Session, Turn};
use crate::{
    engine::{CameraSetup, Problem},
    quality::{CapturePlan, camera_outgoing, camera_plan},
};

#[derive(Debug, Default)]
pub(super) struct Camera {
    turn: Turn,
    wanted: Option<Wanted>,
    /// Why the last test did not work.
    problem: Option<Problem>,
}

#[derive(Debug)]
struct Wanted {
    turn: u32,
    device: Option<String>,
    capture: CapturePlan,
    /// The size of its pictures, once there are some.
    size: Option<(u32, u32)>,
    /// How many sizes it is sent in: the one thing that is settled when it starts.
    sent_sizes: usize,
    /// The device it had, while another one opens.
    #[expect(
        clippy::option_option,
        reason = "the one of the system is none of them"
    )]
    before: Option<Option<String>>,
    is_on: bool,
    /// Only this client sees it.
    is_test: bool,
}

impl Camera {
    pub(super) const fn is_wanted(&self) -> bool {
        matches!(&self.wanted, Some(it) if !it.is_test)
    }

    pub(super) const fn is_on(&self) -> bool {
        matches!(&self.wanted, Some(it) if it.is_on && !it.is_test)
    }

    pub(super) const fn is_starting(&self) -> bool {
        matches!(&self.wanted, Some(it) if !it.is_on && !it.is_test)
    }

    pub(super) const fn is_tested(&self) -> bool {
        matches!(&self.wanted, Some(it) if it.is_test)
    }

    pub(super) const fn problem(&self) -> Option<Problem> {
        self.problem
    }

    pub(super) fn setup(&self) -> Option<CameraSetup> {
        self.wanted.as_ref().map(|it| CameraSetup {
            turn: it.turn,
            device: it.device.clone(),
            capture: it.capture,
        })
    }

    /// Is not in the call any more. A test goes on.
    pub(super) fn off(&mut self) {
        self.wanted = self.wanted.take().filter(|it| it.is_test);
    }
}

impl Session {
    /// Turns the camera on or off. While one opens nothing happens: that may take seconds,
    /// and an impatient second click is not "off".
    pub fn toggle_camera(&mut self, now: Duration) {
        if self.call.is_none() || self.camera.is_starting() {
            return;
        }
        if self.camera.is_on() {
            self.end_camera(now);
        } else if let Some(tested) = &mut self.camera.wanted {
            // It is open already, or about to be.
            tested.is_test = false;
            if tested.is_on {
                self.send_camera();
                self.say_status();
            }
        } else {
            self.open_camera(false);
        }
        self.settle(now);
    }

    /// Opens the camera for this client alone, with a call or without one. Does nothing
    /// while it is on: there is something to look at already.
    pub fn test_camera(&mut self, now: Duration) {
        self.camera.problem = None;
        if self.camera.wanted.is_none() {
            self.open_camera(true);
        }
        self.settle(now);
    }

    /// Closes the camera again, unless the call has it.
    pub fn stop_testing_camera(&mut self, now: Duration) {
        self.camera.problem = None;
        if self.camera.is_tested() {
            self.camera.wanted = None;
            self.set_up();
        }
        self.settle(now);
    }

    fn open_camera(&mut self, is_test: bool) {
        let (capture, _) = camera_plan(self.settings.camera_quality, &self.limits.camera);
        self.camera.wanted = Some(Wanted {
            turn: self.camera.turn.next(),
            device: self.settings.camera.clone(),
            capture,
            size: None,
            sent_sizes: 0,
            before: None,
            is_on: false,
            is_test,
        });
        self.set_up();
    }

    pub(super) fn end_camera(&mut self, now: Duration) {
        self.camera.off();
        if let Some(call) = &mut self.call {
            call.media.unpublish(Source::Camera, now);
        }
        self.set_up();
        self.say_status();
    }

    pub(super) fn camera_opened(&mut self, turn: u32, size: (u32, u32)) {
        let Some(wanted) = self.camera.wanted.as_mut().filter(|it| it.turn == turn) else {
            return;
        };
        wanted.size = Some(size);
        wanted.before = None;
        wanted.is_on = true;
        self.send_camera();
        self.say_status();
    }

    /// Sends what is captured with the quality of now.
    pub(super) fn send_camera(&mut self) {
        let (_, full) = camera_plan(self.settings.camera_quality, &self.limits.camera);
        let (Some(call), Some(wanted)) = (&mut self.call, &mut self.camera.wanted) else {
            return;
        };
        let Some(size) = wanted.size.filter(|_| !wanted.is_test) else {
            return;
        };
        let outgoing = self.effort.ease(camera_outgoing(size, full));
        if call.media.sends(Source::Camera) && wanted.sent_sizes == outgoing.sizes.len() {
            call.media
                .set_quality(Source::Camera, outgoing.layers, outgoing.keep);
        } else {
            wanted.sent_sizes = outgoing.sizes.len();
            call.media.publish(Source::Camera, outgoing);
        }
    }

    pub(super) fn camera_failed(&mut self, turn: u32, problem: Problem, now: Duration) {
        let Some(wanted) = self.camera.wanted.as_mut().filter(|it| it.turn == turn) else {
            return;
        };
        if let Some(before) = wanted.before.take() {
            // The setting goes back to the one that worked.
            wanted.turn = self.camera.turn.next();
            wanted.device.clone_from(&before);
            self.settings.camera.clone_from(&before);
            self.actions
                .push_back(Action::Choose(Choice::Camera(before)));
            self.notice(Notice::CameraNotSwitched);
            self.set_up();
            return;
        }
        if wanted.is_test {
            self.camera.wanted = None;
            self.camera.problem = Some(problem);
            self.set_up();
            return;
        }
        let notice = if wanted.is_on {
            Notice::CameraLost(problem)
        } else {
            Notice::NoCamera(problem)
        };
        self.notice(notice);
        self.end_camera(now);
    }

    /// Another device or another quality was chosen, or the server allows something else.
    pub(super) fn camera_choice_changed(&mut self) {
        let (capture, _) = camera_plan(self.settings.camera_quality, &self.limits.camera);
        let Some(wanted) = &mut self.camera.wanted else {
            return;
        };
        // "Any" never takes a camera away that is on.
        let is_other = self.settings.camera.is_some() && self.settings.camera != wanted.device;
        if is_other {
            let before = std::mem::replace(&mut wanted.device, self.settings.camera.clone());
            // Whoever tests one wants to know that it does not work.
            if wanted.is_on && wanted.before.is_none() && !wanted.is_test {
                wanted.before = Some(before);
            }
        }
        if is_other || wanted.capture != capture {
            wanted.capture = capture;
            wanted.turn = self.camera.turn.next();
        }
        self.send_camera();
    }
}
