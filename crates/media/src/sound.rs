//! The sound of bots: they send Opus packets, and here they become the stream a
//! browser would have sent.

use std::{collections::VecDeque, time::Duration};

use tokio::time::Instant;

/// How much a bot can send ahead. What comes beyond it is dropped.
const MAX_AHEAD: Duration = Duration::from_secs(10);
/// Samples in a second, whatever a packet was recorded with.
const RATE: u32 = 48_000;
/// The longest an Opus packet can last, in samples.
const LONGEST: u32 = RATE * 120 / 1000;

/// The packets a bot sent that were not due yet.
#[derive(Debug, Default)]
pub struct Playback {
    waiting: VecDeque<(Vec<u8>, u32)>,
    ahead: u64,
    due: Option<Instant>,
    sequence: u16,
    timestamp: u32,
}

impl Playback {
    /// Takes the next packet, unless it is none or too many wait.
    pub fn push(&mut self, opus: Vec<u8>, now: Instant) {
        let Some(samples) = duration_of(&opus) else {
            return;
        };
        if duration(self.ahead) >= MAX_AHEAD {
            return;
        }

        self.waiting.push_back((opus, samples));
        self.ahead += u64::from(samples);
        // After a pause the first packet is due at once.
        self.due = Some(self.due.map_or(now, |due| due.max(now)));
    }

    /// When the next packet is to be sent, if one waits.
    pub fn next_at(&self) -> Option<Instant> {
        self.due.filter(|_| !self.waiting.is_empty())
    }

    /// The next packet as RTP, for a stream with this number.
    pub fn pop(&mut self, stream: u32, payload_type: u8) -> Option<Vec<u8>> {
        let (opus, samples) = self.waiting.pop_front()?;

        let mut packet = Vec::with_capacity(12 + opus.len());
        packet.extend([0x80, payload_type & 0x7f]);
        packet.extend(self.sequence.to_be_bytes());
        packet.extend(self.timestamp.to_be_bytes());
        packet.extend(stream.to_be_bytes());
        packet.extend(opus);

        self.sequence = self.sequence.wrapping_add(1);
        self.timestamp = self.timestamp.wrapping_add(samples);
        self.ahead = self.ahead.saturating_sub(u64::from(samples));
        self.due = self.due.map(|due| due + duration(samples.into()));
        Some(packet)
    }
}

fn duration(samples: u64) -> Duration {
    Duration::from_micros(samples * 1000 / u64::from(RATE / 1000))
}

/// How many samples a packet lasts, from its first bytes (RFC 6716, 3.1).
fn duration_of(opus: &[u8]) -> Option<u32> {
    let head = *opus.first()?;
    let frame = match head >> 3 {
        mode @ 0..12 => [480, 960, 1920, 2880][usize::from(mode % 4)],
        mode @ 12..16 => [480, 960][usize::from(mode % 2)],
        mode => [120, 240, 480, 960][usize::from(mode % 4)],
    };
    let count = match head & 0b11 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(opus.get(1)? & 0b11_1111),
    };

    Some(frame * count).filter(|samples| (1..=LONGEST).contains(samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 20 ms in one frame, as nearly everything sends it.
    const USUAL: u8 = 0b1111_1000;

    fn after(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    #[test]
    fn the_first_bytes_tell_how_long_a_packet_lasts() {
        assert_eq!(duration_of(&[USUAL, 1, 2]), Some(960));
        assert_eq!(duration_of(&[USUAL | 1, 1, 2]), Some(1920));
        assert_eq!(duration_of(&[USUAL | 3, 3, 2]), Some(2880));
        assert_eq!(duration_of(&[0]), Some(480));
        assert_eq!(duration_of(&[]), None);
        assert_eq!(duration_of(&[USUAL | 3, 63]), None);
    }

    #[test]
    fn packets_that_come_at_once_go_out_one_after_another() {
        let now = Instant::now();
        let mut playback = Playback::default();
        playback.push(vec![USUAL], now);
        playback.push(vec![USUAL], now);

        assert_eq!(playback.next_at(), Some(now));
        let first = playback.pop(7, 100).unwrap();
        assert_eq!(playback.next_at(), Some(now + after(20)));
        let second = playback.pop(7, 100).unwrap();
        assert_eq!(playback.next_at(), None);

        assert_eq!(first, [0x80, 100, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, USUAL]);
        assert_eq!(second[2..8], [0, 1, 0, 0, 3, 192]);
    }

    #[test]
    fn after_a_pause_it_goes_on_at_once_and_not_with_what_it_missed() {
        let now = Instant::now();
        let mut playback = Playback::default();
        playback.push(vec![USUAL], now);
        playback.pop(7, 100);

        playback.push(vec![USUAL], now + after(5000));

        assert_eq!(playback.next_at(), Some(now + after(5000)));
    }

    #[test]
    fn a_bot_cannot_send_more_than_ten_seconds_ahead() {
        let now = Instant::now();
        let mut playback = Playback::default();
        for _ in 0..1000 {
            playback.push(vec![USUAL], now);
        }

        assert_eq!(playback.waiting.len(), 500);
    }
}
