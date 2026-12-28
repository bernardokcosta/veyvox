//! Workers that really end, killed the way a fault of the core ends them. The program
//! has nothing in it for that: a test finds its processes from outside.
#![cfg(target_os = "linux")]
#![expect(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "a test ends with them"
)]

use std::{
    fs,
    net::{Ipv4Addr, TcpListener, UdpSocket},
    process::Stdio,
    time::Duration,
};

use serde_json::json;
use tokio::{
    io::BufReader,
    process::{Child, ChildStdin, ChildStdout, Command},
    time::{Instant, sleep, timeout},
};
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::media::{
    Allowed, Direction, FromMedia, MediaEvent, MediaRequest, Peer, ToMedia, Workers,
};

const ALICE: Peer = 1;
const BOB: Peer = 2;
const CAROL: Peer = 3;
const HERE: ConversationId = ConversationId::new(1);
const THERE: ConversationId = ConversationId::new(2);

/// Longer than anything here takes, waits between two starts included.
const PATIENCE: Duration = Duration::from_secs(45);
/// Long enough to notice something that should not happen.
const MOMENT: Duration = Duration::from_millis(500);

/// The program, as the server runs it.
struct Media {
    process: Child,
    orders: Option<ChildStdin>,
    events: BufReader<ChildStdout>,
    port: u16,
    workers: Workers,
    /// What came while something else was waited for.
    kept: Vec<(Peer, MediaEvent)>,
}

impl Media {
    fn start(port: u16, workers: u16) -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_veyvox-media"))
            .env("MEDIA_PORT", port.to_string())
            .env("MEDIA_WORKERS", workers.to_string())
            .env("MEDIA_LISTEN", Ipv4Addr::LOCALHOST.to_string())
            .env("MEDIA_PUBLIC_HOST", Ipv4Addr::LOCALHOST.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();

        Self {
            orders: process.stdin.take(),
            events: BufReader::new(process.stdout.take().unwrap()),
            process,
            port,
            workers: Workers::default(),
            kept: Vec::new(),
        }
    }

    /// One whose workers all run.
    async fn ready(workers: u16) -> Self {
        let mut media = Self::start(free_ports(workers), workers);
        media.wait_for_workers(workers).await;
        media
    }

    async fn tell(&mut self, order: ToMedia) {
        let orders = self.orders.as_mut().unwrap();
        veyvox_link::write(orders, &order).await.unwrap();
    }

    async fn enter(&mut self, peer: Peer, room: ConversationId) {
        self.tell(ToMedia::Enter {
            peer,
            room,
            user_id: UserId::new(peer),
            allowed: Allowed::ALL,
        })
        .await;
    }

    async fn hear(&mut self) {
        let event = timeout(PATIENCE, veyvox_link::read(&mut self.events))
            .await
            .expect("it says nothing")
            .unwrap()
            .expect("it ended");
        match event {
            FromMedia::Tell { peer, event } => self.kept.push((peer, event)),
            FromMedia::Workers(workers) => self.workers = workers,
            FromMedia::Started | FromMedia::Recovered { .. } => {}
        }
    }

    async fn wait_for_workers(&mut self, available: u16) {
        while self.workers.available != available {
            self.hear().await;
        }
    }

    async fn wait_for(&mut self, peer: Peer, is_it: impl Fn(&MediaEvent) -> bool) -> MediaEvent {
        loop {
            let found = self
                .kept
                .iter()
                .position(|(to, event)| *to == peer && is_it(event));
            if let Some(index) = found {
                return self.kept.remove(index).1;
            }
            self.hear().await;
        }
    }

    /// The connection somebody got, and its port.
    async fn connection_of(&mut self, peer: Peer) -> (String, u16) {
        let ready = self
            .wait_for(peer, |event| matches!(event, MediaEvent::Ready { .. }))
            .await;
        let MediaEvent::Ready { send, .. } = ready else {
            unreachable!()
        };
        let port = send["iceCandidates"][0]["port"].as_u64().unwrap();
        (
            send["id"].as_str().unwrap().to_owned(),
            u16::try_from(port).unwrap(),
        )
    }

    /// Whether the connection somebody got still exists.
    async fn is_connected(&mut self, peer: Peer) -> bool {
        for (id, request) in [
            MediaRequest::Listen {
                rtp_capabilities: json!({ "codecs": [], "headerExtensions": [] }),
            },
            MediaRequest::Restart {
                direction: Direction::Send,
            },
        ]
        .into_iter()
        .enumerate()
        {
            let id = u32::try_from(id).unwrap();
            self.tell(ToMedia::Ask { peer, id, request }).await;
            let answer = self
                .wait_for(
                    peer,
                    |event| matches!(event, MediaEvent::Answer { id: of, .. } if *of == id),
                )
                .await;
            if matches!(answer, MediaEvent::Answer { error: Some(_), .. }) {
                return false;
            }
        }
        true
    }

    /// Hears everything there is for a moment.
    async fn listen_for_a_moment(&mut self) {
        let until = Instant::now() + MOMENT;
        while let Ok(event) =
            tokio::time::timeout_at(until, veyvox_link::read(&mut self.events)).await
        {
            if let FromMedia::Tell { peer, event } = event.unwrap().unwrap() {
                self.kept.push((peer, event));
            }
        }
    }

    fn id(&self) -> u32 {
        self.process.id().unwrap()
    }

    /// The process of the worker with a port, if it runs.
    fn worker(&self, index: u16) -> Option<u32> {
        let port = format!("MEDIA_PORT={}", self.port + index);
        children_of(self.id()).into_iter().find(|id| {
            fs::read_to_string(format!("/proc/{id}/environ"))
                .is_ok_and(|environment| environment.split('\0').any(|one| one == port))
        })
    }

    async fn end_worker(&self, index: u16) {
        signal("ABRT", self.worker(index).unwrap()).await;
    }
}

async fn signal(name: &str, process: u32) {
    let status = Command::new("kill")
        .arg(format!("-{name}"))
        .arg(process.to_string())
        .status()
        .await
        .unwrap();
    assert!(status.success());
}

/// Whether a process does anything. One that ended is listed until somebody asks how.
fn is_running(process: u32) -> bool {
    fs::read_to_string(format!("/proc/{process}/stat"))
        .is_ok_and(|stat| !stat.rsplit(')').next().unwrap().starts_with(" Z"))
}

fn children_of(parent: u32) -> Vec<u32> {
    fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .filter(|id| {
            // The parent is the second word after the name, which is in brackets.
            fs::read_to_string(format!("/proc/{id}/stat")).is_ok_and(|stat| {
                stat.rsplit(')')
                    .next()
                    .and_then(|rest| rest.split_whitespace().nth(1))
                    == Some(&parent.to_string())
            })
        })
        .collect()
}

/// Ports nobody uses, one after the other. The range is not one the system gives away.
fn free_ports(count: u16) -> u16 {
    static NEXT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(21_000);

    loop {
        let first = NEXT.fetch_add(count, std::sync::atomic::Ordering::Relaxed);
        assert!(first < 30_000, "no port is free");
        if (first..first + count).all(|port| take(port).is_some()) {
            return first;
        }
    }
}

fn take(port: u16) -> Option<(UdpSocket, TcpListener)> {
    let address = (Ipv4Addr::LOCALHOST, port);
    Some((
        UdpSocket::bind(address).ok()?,
        TcpListener::bind(address).ok()?,
    ))
}

#[tokio::test]
async fn the_end_of_a_worker_interrupts_only_its_own_calls() {
    let mut media = Media::ready(2).await;
    let program = media.id();
    media.enter(ALICE, HERE).await;
    media.enter(BOB, HERE).await;
    media.enter(CAROL, THERE).await;
    let before = media.connection_of(ALICE).await;
    media.connection_of(BOB).await;
    let of_carol = media.connection_of(CAROL).await;
    let healthy = media.worker(1);

    media.end_worker(0).await;
    let after = media.connection_of(ALICE).await;
    let of_bob = media.connection_of(BOB).await;
    media.wait_for_workers(2).await;
    media.listen_for_a_moment().await;

    assert_eq!((before.1, of_carol.1), (media.port, media.port + 1));
    assert_ne!(before.0, after.0);
    assert_eq!((after.1, of_bob.1), (media.port + 1, media.port + 1));
    assert!(media.kept.is_empty(), "{:?}", media.kept);
    assert_eq!((media.id(), media.worker(1)), (program, healthy));
    assert!(media.is_connected(CAROL).await);
}

#[tokio::test]
async fn a_call_waits_for_the_only_worker_and_goes_on_with_the_same_port() {
    let mut media = Media::ready(1).await;
    media.enter(ALICE, HERE).await;
    let before = media.connection_of(ALICE).await;

    media.end_worker(0).await;
    let gone = media.wait_for(ALICE, |_| true).await;
    let after = media.connection_of(ALICE).await;

    assert_eq!(gone, MediaEvent::Unavailable);
    assert_eq!(before.1, after.1);
    assert_ne!(before.0, after.0);
    assert!(media.is_connected(ALICE).await);
}

#[tokio::test]
async fn a_port_that_is_taken_costs_one_worker_until_it_is_free() {
    let port = free_ports(2);
    let taken = take(port).unwrap();
    let mut media = Media::start(port, 2);
    media.wait_for_workers(1).await;

    media.enter(ALICE, HERE).await;
    let connection = media.connection_of(ALICE).await;
    drop(taken);
    media.wait_for_workers(2).await;
    media.listen_for_a_moment().await;

    assert_eq!(connection.1, port + 1);
    // The call stays where it is.
    assert!(media.kept.is_empty(), "{:?}", media.kept);
}

/// Each position ends twice, because the waits between its starts grow. Memory is
/// measured in the lab: here it would depend on what else the computer does.
#[tokio::test]
async fn ten_ends_leave_nothing_behind() {
    const WORKERS: u16 = 5;
    const ENDS: u16 = 10;

    let mut media = Media::ready(WORKERS).await;
    media.enter(ALICE, HERE).await;
    media.connection_of(ALICE).await;
    let count = |what| {
        let path = format!("/proc/{}/{what}", media.id());
        fs::read_dir(path).unwrap().count()
    };
    let (files, threads) = (count("fd"), count("task"));

    for end in 0..ENDS {
        media.end_worker(end % WORKERS).await;
        media.wait_for_workers(WORKERS - 1).await;
        media.wait_for_workers(WORKERS).await;
    }

    let count = |what| {
        let path = format!("/proc/{}/{what}", media.id());
        fs::read_dir(path).unwrap().count()
    };
    assert_eq!(count("fd"), files);
    assert!(count("task") <= threads + 1);
    assert_eq!(children_of(media.id()).len(), usize::from(WORKERS));
    assert_eq!(media.workers.failures, u64::from(ENDS));
    assert_eq!(media.workers.starts, u64::from(ENDS + WORKERS));
    assert!(media.is_connected(ALICE).await);
}

#[tokio::test]
async fn nothing_is_started_again_once_the_server_is_gone() {
    let mut media = Media::ready(2).await;
    let healthy = media.worker(1).unwrap();
    media.end_worker(0).await;
    media.wait_for_workers(1).await;

    drop(media.orders.take());
    let status = timeout(PATIENCE, media.process.wait()).await.unwrap();

    assert!(status.unwrap().success());
    // It is killed, which takes the system a moment.
    let is_gone = async {
        while is_running(healthy) {
            sleep(Duration::from_millis(20)).await;
        }
    };
    assert!(timeout(PATIENCE, is_gone).await.is_ok());
    sleep(MOMENT * 2).await;
    assert!(take(media.port).is_some() && take(media.port + 1).is_some());
}

/// The server starts the program again then, which needs its ports.
#[tokio::test]
async fn workers_do_not_outlive_a_supervisor_that_was_killed() {
    let mut media = Media::ready(2).await;

    signal("KILL", media.id()).await;
    media.process.wait().await.unwrap();

    let are_free = async {
        while take(media.port).is_none() || take(media.port + 1).is_none() {
            sleep(Duration::from_millis(20)).await;
        }
    };
    assert!(timeout(PATIENCE, are_free).await.is_ok());
}
