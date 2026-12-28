//! A network that is worse than the one of this computer: carries UDP packets between
//! clients and `veyvox-media`, later than they came and not all of them.

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::{Arc, Condvar, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use serde_json::json;

const HERE: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const LARGEST_PACKET: usize = 2048;
/// What does not go through at once waits this long, then it is lost, as in a router.
const LONGEST_WAIT: Duration = Duration::from_millis(200);
/// A thread that sleeps longer would wake up too late to be exact.
const NAP: Duration = Duration::from_micros(500);

/// What a packet goes through on its way, in each direction.
#[derive(Clone, Copy)]
pub struct Conditions {
    /// How late each packet is.
    pub delay: Duration,
    /// How much later some of them are, at most.
    pub jitter: Duration,
    /// How many are lost, from 0 to 1.
    pub loss: f64,
    /// How many bits a client gets in a second. 0 is as many as there are.
    pub bits_per_second: f64,
}

/// Listens here on the ports that `target` listens on, until the program is ended.
pub fn run(target: IpAddr, ports: &[u16], conditions: Conditions) -> Result<()> {
    let road = Arc::new(Road::default());
    for (index, port) in (0..).zip(ports) {
        let socket = UdpSocket::bind((HERE, *port)).with_context(|| format!("port {port}"))?;
        let entrance = Entrance {
            socket: Arc::new(socket),
            target: SocketAddr::new(target, *port),
            conditions,
            road: Arc::clone(&road),
            seed: (index + 1) << 32,
        };
        thread::spawn(move || entrance.let_in());
    }
    println!("{}", json!({ "ready": ports }));
    road.carry()
}

/// A port that clients send to.
struct Entrance {
    socket: Arc<UdpSocket>,
    target: SocketAddr,
    conditions: Conditions,
    road: Arc<Road>,
    seed: u64,
}

impl Entrance {
    fn let_in(self) {
        let mut ways: HashMap<SocketAddr, (Arc<UdpSocket>, Lane)> = HashMap::new();
        let mut data = [0; LARGEST_PACKET];
        loop {
            let (length, client) = match self.socket.recv_from(&mut data) {
                Ok(received) => received,
                // Windows says here that nobody took an earlier packet.
                Err(error) if error.kind() == ErrorKind::ConnectionReset => continue,
                Err(_) => return,
            };
            if !ways.contains_key(&client) {
                let seed = self.seed + 2 * ways.len() as u64;
                let Ok(way) = self.open_way_back(client, seed) else {
                    continue;
                };
                // Only what clients get is narrow: that is what a call is short of.
                let conditions = Conditions {
                    bits_per_second: 0.0,
                    ..self.conditions
                };
                ways.insert(client, (way, Lane::new(conditions, seed + 1)));
            }
            if let Some((way, lane)) = ways.get_mut(&client) {
                self.road.take(lane, way, self.target, &data[..length]);
            }
        }
    }

    /// Gives a client a socket of its own, which is how the other side tells them apart.
    fn open_way_back(&self, client: SocketAddr, seed: u64) -> Result<Arc<UdpSocket>> {
        let way = Arc::new(UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?);
        let (from, to) = (Arc::clone(&way), Arc::clone(&self.socket));
        let (road, mut lane) = (Arc::clone(&self.road), Lane::new(self.conditions, seed));
        thread::spawn(move || {
            let mut data = [0; LARGEST_PACKET];
            loop {
                match from.recv_from(&mut data) {
                    Ok((length, _)) => road.take(&mut lane, &to, client, &data[..length]),
                    Err(error) if error.kind() == ErrorKind::ConnectionReset => {}
                    Err(_) => return,
                }
            }
        });
        Ok(way)
    }
}

/// One direction of one client.
struct Lane {
    conditions: Conditions,
    chance: Chance,
    /// When everything that is on its way has gone through.
    free_at: Instant,
}

impl Lane {
    fn new(conditions: Conditions, seed: u64) -> Self {
        Self {
            conditions,
            chance: Chance(seed),
            free_at: Instant::now(),
        }
    }

    /// When a packet arrives that comes now, unless it is lost.
    fn arrival(&mut self, now: Instant, bytes: usize) -> Option<Instant> {
        let Conditions {
            delay,
            jitter,
            loss,
            bits_per_second,
        } = self.conditions;
        if self.chance.next() < loss {
            return None;
        }

        let mut leaves = now;
        if bits_per_second > 0.0 {
            let bits = f64::from(u32::try_from(bytes * 8).unwrap_or(u32::MAX));
            leaves = self.free_at.max(now) + Duration::from_secs_f64(bits / bits_per_second);
            if leaves > now + LONGEST_WAIT {
                return None;
            }
            self.free_at = leaves;
        }
        Some(leaves + delay + jitter.mul_f64(self.chance.next()))
    }
}

/// Numbers from 0 to 1 that are the same in every run (`SplitMix64`).
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let high = u32::try_from((mixed ^ (mixed >> 31)) >> 32).unwrap_or_default();
        f64::from(high) / (f64::from(u32::MAX) + 1.0)
    }
}

/// All packets that are on their way.
#[derive(Default)]
struct Road {
    packets: Mutex<BinaryHeap<Reverse<Packet>>>,
    news: Condvar,
}

struct Packet {
    arrives: Instant,
    socket: Arc<UdpSocket>,
    to: SocketAddr,
    data: Vec<u8>,
}

impl Road {
    fn take(&self, lane: &mut Lane, socket: &Arc<UdpSocket>, to: SocketAddr, data: &[u8]) {
        let Some(arrives) = lane.arrival(Instant::now(), data.len()) else {
            return;
        };
        self.packets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Reverse(Packet {
                arrives,
                socket: Arc::clone(socket),
                to,
                data: data.to_vec(),
            }));
        self.news.notify_one();
    }

    fn carry(&self) -> ! {
        let mut packets = self.packets.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let wait = packets
                .peek()
                .map(|Reverse(next)| next.arrives.saturating_duration_since(Instant::now()));
            packets = match wait {
                None => self
                    .news
                    .wait(packets)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(Duration::ZERO) => {
                    if let Some(Reverse(packet)) = packets.pop() {
                        // A client that is gone does not take it, which is nothing to stop for.
                        let _ = packet.socket.send_to(&packet.data, packet.to);
                    }
                    packets
                }
                Some(wait) => {
                    drop(packets);
                    thread::sleep(wait.min(NAP));
                    self.packets.lock().unwrap_or_else(PoisonError::into_inner)
                }
            };
        }
    }
}

impl Ord for Packet {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.arrives.cmp(&other.arrives)
    }
}

impl PartialOrd for Packet {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Packet {
    fn eq(&self, other: &Self) -> bool {
        self.arrives == other.arrives
    }
}

impl Eq for Packet {}

#[cfg(test)]
mod tests {
    use super::*;

    const PERFECT: Conditions = Conditions {
        delay: Duration::ZERO,
        jitter: Duration::ZERO,
        loss: 0.0,
        bits_per_second: 0.0,
    };

    #[test]
    fn loses_as_many_as_it_was_told_to_and_the_same_ones_each_time() {
        let conditions = Conditions {
            loss: 0.03,
            ..PERFECT
        };
        let now = Instant::now();
        let lost = || -> Vec<bool> {
            let mut lane = Lane::new(conditions, 7);
            (0..100_000)
                .map(|_| lane.arrival(now, 100).is_none())
                .collect()
        };

        let count = lost().into_iter().filter(|is_lost| *is_lost).count();
        assert!((2_800..3_200).contains(&count), "{count} of 100,000");
        assert_eq!(lost(), lost());
    }

    #[test]
    fn is_as_late_as_it_was_told_to_be() {
        let mut lane = Lane::new(
            Conditions {
                delay: Duration::from_millis(40),
                jitter: Duration::from_millis(10),
                ..PERFECT
            },
            1,
        );
        let now = Instant::now();
        for _ in 0..1_000 {
            let delay = lane.arrival(now, 100).unwrap() - now;
            assert!((40..=50).contains(&delay.as_millis()), "{delay:?}");
        }
    }

    #[test]
    fn a_narrow_line_lets_through_what_fits_and_loses_the_rest() {
        let mut lane = Lane::new(
            Conditions {
                bits_per_second: 80_000.0,
                ..PERFECT
            },
            1,
        );
        let now = Instant::now();
        // 100 bytes take 10 ms, and 200 ms are kept.
        let through = (0..100)
            .filter_map(|_| lane.arrival(now, 100))
            .collect::<Vec<_>>();
        assert_eq!(through.len(), 20);
        assert_eq!(through[0] - now, Duration::from_millis(10));
        assert_eq!(through[19] - now, Duration::from_millis(200));
    }
}
