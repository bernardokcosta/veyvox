//! Keys of X11, through the raw events of `XInput`.
//!
//! They come whatever window is in front, and also while one has all keys for itself. On
//! Wayland this is not used, see `crate::keys::portal`.

use std::{
    os::fd::AsFd as _,
    thread::{self, JoinHandle},
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    io::Errno,
    pipe::{PipeFlags, pipe_with},
};
use x11rb::{
    connection::{Connection as _, RequestConnection as _},
    protocol::{
        Event,
        xinput::{self, ConnectionExt as _, Device, EventMask, XIEventMask},
    },
    rust_connection::RustConnection,
};

use crate::keys::{Input, KeysError, Sink, meant};

/// How much further X11 counts than Linux.
const OFFSET: u32 = 8;

/// Anybody may listen.
pub(crate) const fn is_allowed(_asks: bool) -> bool {
    true
}

/// A thread that is told about keys until this is dropped.
pub(crate) struct Listener {
    thread: Option<JoinHandle<()>>,
    /// Nothing is written there. The thread ends when it is closed.
    end: Option<rustix::fd::OwnedFd>,
}

impl Listener {
    /// Buttons always come too: X11 tells no moves with them.
    pub(crate) fn start(sink: Sink, _has_mouse: bool) -> Result<Self, KeysError> {
        let connection = connect().map_err(|error| KeysError::Failed(error.to_string()))?;
        let pipe = pipe_with(PipeFlags::CLOEXEC);
        let (ended, end) = pipe.map_err(|error| KeysError::Failed(error.to_string()))?;
        let thread = thread::Builder::new().name("keys".to_owned());
        let thread = thread
            .spawn(move || {
                if let Err(error) = listen(&connection, &ended, &sink) {
                    tracing::warn!(%error, "X11 tells nothing about keys any more");
                }
                sink(Input::Lost);
            })
            .map_err(|error| KeysError::Failed(error.to_string()))?;
        Ok(Self {
            thread: Some(thread),
            end: Some(end),
        })
    }

    #[expect(clippy::unused_self, reason = "it is not so on every system")]
    pub(crate) const fn has_mouse(&self) -> bool {
        true
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.end = None;
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

type Error = Box<dyn std::error::Error + Send + Sync>;

fn connect() -> Result<RustConnection, Error> {
    let (connection, screen) = RustConnection::connect(None)?;
    connection
        .extension_information(xinput::X11_EXTENSION_NAME)?
        .ok_or("X11 has no XInput")?;
    // Since 2.1 raw events come also while another window has the keyboard for itself.
    connection.xinput_xi_query_version(2, 2)?.reply()?;
    let root = connection
        .setup()
        .roots
        .get(screen)
        .ok_or("X11 has no screen")?
        .root;
    let mask = EventMask {
        deviceid: Device::ALL_MASTER.into(),
        mask: vec![
            XIEventMask::RAW_KEY_PRESS
                | XIEventMask::RAW_KEY_RELEASE
                | XIEventMask::RAW_BUTTON_PRESS
                | XIEventMask::RAW_BUTTON_RELEASE,
        ],
    };
    connection.xinput_xi_select_events(root, &[mask])?.check()?;
    connection.flush()?;
    Ok(connection)
}

fn listen(
    connection: &RustConnection,
    ended: &rustix::fd::OwnedFd,
    sink: &Sink,
) -> Result<(), Error> {
    loop {
        while let Some(event) = connection.poll_for_event()? {
            if let Some(input) = input(&event) {
                sink(input);
            }
        }
        let mut waited = [
            PollFd::new(ended, PollFlags::IN),
            PollFd::from_borrowed_fd(connection.stream().as_fd(), PollFlags::IN),
        ];
        match poll(&mut waited, None) {
            Ok(_) if !waited[0].revents().is_empty() => return Ok(()),
            Ok(_) | Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

fn input(event: &Event) -> Option<Input> {
    match event {
        Event::XinputRawKeyPress(event) => key(event.detail, true),
        Event::XinputRawKeyRelease(event) => key(event.detail, false),
        Event::XinputRawButtonPress(event) => button(event.detail, true),
        Event::XinputRawButtonRelease(event) => button(event.detail, false),
        _ => None,
    }
}

fn key(number: u32, is_down: bool) -> Option<Input> {
    let number = number.checked_sub(OFFSET)?;
    let place = meant(|place| u32::from(place.linux) == number)?;
    let code = place.code;
    Some(Input::Key { code, is_down })
}

/// Between the wheel and the buttons on the side X11 counts the directions of the wheel.
const fn button(number: u32, is_down: bool) -> Option<Input> {
    let button = match number {
        2 => 3,
        8 => 4,
        9 => 5,
        _ => return None,
    };
    Some(Input::Button { button, is_down })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use rstest::rstest;
    use tokio::sync::mpsc;
    use x11rb::{
        CURRENT_TIME, NONE,
        protocol::{
            xproto::{BUTTON_PRESS_EVENT, KEY_PRESS_EVENT, KEY_RELEASE_EVENT},
            xtest::ConnectionExt as _,
        },
    };

    use super::*;
    use crate::keys::{Combination, Keys, Press};

    #[rstest]
    #[case(58, Some("KeyM"))]
    #[case(191, Some("F13"))]
    #[case::other(255, None)]
    #[case::none(3, None)]
    fn a_number_means_a_key(#[case] number: u32, #[case] code: Option<&'static str>) {
        let input = code.map(|code| Input::Key {
            code,
            is_down: true,
        });

        assert_eq!(key(number, true), input);
    }

    #[test]
    fn the_wheel_does_not_press_a_button() {
        let pressed = (1..=10).filter_map(|number| button(number, true));

        assert_eq!(pressed.count(), 3);
    }

    /// Needs an X11 of its own: `xvfb-run cargo test -- --ignored`.
    #[tokio::test]
    #[ignore = "presses keys"]
    async fn keys_begin_and_end_something_while_no_window_is_open() {
        let (tell, mut told) = mpsc::unbounded_channel();
        let mut keys = Keys::new(move |press: Press<char>| {
            let _ = tell.send(press);
        });
        let combination = |names: &[&str], button| Combination {
            keys: names.iter().map(|it| (*it).to_owned()).collect(),
            button,
        };
        keys.follow(vec![
            ('m', combination(&["ControlLeft", "KeyM"], None)),
            ('w', combination(&[], Some(3))),
        ])
        .unwrap();

        let (own, _) = RustConnection::connect(None).unwrap();
        let fake = |kind, detail| {
            own.xtest_fake_input(kind, detail, CURRENT_TIME, NONE, 0, 0, 0)
                .unwrap()
                .check()
                .unwrap();
        };
        fake(KEY_PRESS_EVENT, 37);
        fake(KEY_PRESS_EVENT, 58);
        fake(KEY_RELEASE_EVENT, 58);
        fake(BUTTON_PRESS_EVENT, 2);
        for expected in [('m', true), ('m', false), ('w', true)] {
            let press = tokio::time::timeout(Duration::from_secs(5), told.recv());
            let press = press.await.unwrap().unwrap();
            assert_eq!((press.action, press.is_down), expected);
        }

        // Whatever is held ends with the keys.
        keys.follow(Vec::new()).unwrap();
        let press = told.try_recv().unwrap();
        assert_eq!((press.action, press.is_down), ('w', false));
        fake(KEY_RELEASE_EVENT, 37);
    }
}
