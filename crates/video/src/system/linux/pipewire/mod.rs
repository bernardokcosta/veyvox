//! The pictures of a screen or window that somebody chose, through `PipeWire`.
//!
//! They come in memory. Pictures that stay on the graphics card would save a copy, but not
//! every driver can give them to an encoder.

mod format;
#[expect(unsafe_code, reason = "the functions of a library of the system")]
mod library;
mod pod;
#[expect(
    unsafe_code,
    reason = "calls to a library of the system, and what it calls"
)]
mod stream;

use std::{os::fd::OwnedFd, sync::Arc};

use super::portal;
use crate::{Plan, Problem, live, screen::See, worker::Work};

/// Lets the person choose, and captures that until it is told to stop or somebody ends it.
pub(super) fn capture(
    plan: Plan,
    work: &Arc<Work>,
    opened: &mut dyn FnMut(),
    see: See,
) -> Result<(), Problem> {
    // The system shows for as long as this is kept that the screen is seen.
    let (_shown, (remote, node)) = portal::ask(work)?;
    receive(remote, node, plan, work, opened, see)
}

/// Captures a node of `PipeWire`, through a connection that sees it.
fn receive(
    remote: OwnedFd,
    node: u32,
    plan: Plan,
    work: &Arc<Work>,
    opened: &mut dyn FnMut(),
    see: See,
) -> Result<(), Problem> {
    let mut stream = stream::Reception::open(remote, node, plan, work)?;
    live::run(&mut stream, plan, work, opened, see)
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        os::unix::net::UnixStream,
        path::PathBuf,
        sync::mpsc::{Receiver, channel},
        time::{Duration, Instant},
    };

    use super::*;
    use crate::{MemoryPicture, Picture, Size, worker::Worker};

    const LONG: Duration = Duration::from_secs(5);
    const PLAN: Plan = Plan {
        most: Some(Size::new(320, 180)),
        rate: 20,
    };

    type Pictures = Receiver<(Arc<dyn Picture>, Instant)>;

    /// Takes the pictures of a node, which has to be red all over.
    fn open() -> (Worker, Pictures, Receiver<Problem>) {
        let node = env::var("VEYVOX_TEST_NODE").unwrap().parse().unwrap();
        let place = PathBuf::from(env::var("XDG_RUNTIME_DIR").unwrap());
        let remote = UnixStream::connect(place.join("pipewire-0")).unwrap();
        let (tell, pictures) = channel();
        let (end, ended) = channel();
        let see: See = Box::new(move |picture, when| {
            let _ = tell.send((picture, when));
        });
        let tell_end = move |problem| {
            let _ = end.send(problem);
        };
        let worker = Worker::open("test", PLAN, tell_end, move |work, opened| {
            receive(remote.into(), node, PLAN, work, opened, see)
        });
        (worker.unwrap(), pictures, ended)
    }

    #[test]
    #[ignore = "needs PipeWire and a node that is red all over: VEYVOX_TEST_NODE is its number"]
    fn pictures_come_as_large_and_as_often_as_was_planned() {
        let (worker, pictures, _) = open();
        let first = pictures.recv_timeout(LONG).unwrap();
        let (last, end) = pictures.iter().take(40).last().unwrap();
        let rate = 40.0 / end.duration_since(first.1).as_secs_f64();
        println!("{rate:.1} pictures per second");

        assert!((15.0..=20.5).contains(&rate));
        assert_eq!(last.size(), Size::new(320, 180));
        let picture = MemoryPicture::copy_of(&*last).unwrap();
        let planes = picture.planes().unwrap();
        // Red.
        assert!(planes.y.iter().all(|light| light.abs_diff(81) <= 2));
        assert!(planes.u.iter().all(|colour| colour.abs_diff(90) <= 2));
        assert!(planes.v.iter().all(|colour| colour.abs_diff(240) <= 2));

        let small = Size::new(160, 90);
        worker.set(Plan {
            most: Some(small),
            ..PLAN
        });
        assert!(pictures.iter().take(20).any(|(one, _)| one.size() == small));
    }

    #[test]
    #[ignore = "as above, and the node has to go within a minute"]
    fn it_is_over_when_the_node_goes() {
        let (_worker, _pictures, ended) = open();

        let problem = ended.recv_timeout(Duration::from_secs(60));
        assert_eq!(problem, Ok(Problem::Missing));
    }
}
