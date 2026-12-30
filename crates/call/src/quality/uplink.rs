//! Keeps a shared screen from filling the upload while a game talks to the server. Left
//! alone the share takes all there is, and every packet of the game then waits behind it.

/// The pictures take about all that the upload is believed to carry.
const FILLED: f64 = 0.85;
/// How many reads in a row: a change of scene fills it for a moment too.
const FILLED_READS: u32 = 3;
/// What is left to the share.
const SHARE_OF_UPLOAD: f64 = 0.6;
const LEAST_KBPS: f64 = 300.0;
/// A limit that still fills the upload goes on down: a second copy comes on top of it.
const LOWER: f64 = 0.8;
/// The estimate only grows with what is sent, so finding more room takes trying.
const RAISE: f64 = 1.5;
const RAISE_AFTER: u32 = 2;
/// The wait after a raise that filled the upload again; each further one doubles it.
const FAILED_RAISE_AFTER: u32 = 16;
const MOST_RAISE_AFTER: u32 = 128;
/// How long a raise has to hold to count as good.
const FAILED_RAISE_READS: u32 = 8;
/// A share that uses less of its limit has nothing to gain from a higher one.
const USED: f64 = 0.8;

/// What a share may send beside a game. Read it once a second.
#[derive(Debug, Clone, PartialEq)]
pub struct ShareLimit {
    kbps: Option<f64>,
    filled_reads: u32,
    calm_reads: u32,
    raise_after: u32,
    /// Since the last raise; `None` when there is none to judge.
    since_raise: Option<u32>,
}

impl Default for ShareLimit {
    fn default() -> Self {
        Self {
            kbps: None,
            filled_reads: 0,
            calm_reads: 0,
            raise_after: RAISE_AFTER,
            since_raise: None,
        }
    }
}

impl ShareLimit {
    /// The most it may send, in bits per second. `None` while it is free.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a cast of a float keeps within the limits of the number"
    )]
    pub fn bitrate(&self) -> Option<u32> {
        self.kbps.map(|kbps| (kbps * 1_000.0) as u32)
    }

    /// What the upload is believed to carry, and what the pictures took of it.
    pub fn read(&mut self, upload_kbps: u32, video_kbps: u32) {
        let (upload, video) = (f64::from(upload_kbps), f64::from(video_kbps));
        self.since_raise = self
            .since_raise
            .filter(|reads| *reads < FAILED_RAISE_READS)
            .map(|reads| reads + 1);

        if video >= upload * FILLED {
            self.filled(upload);
            return;
        }
        self.filled_reads = 0;
        let Some(kbps) = self.kbps.filter(|kbps| video >= kbps * USED) else {
            return;
        };
        self.calm_reads += 1;
        if self.calm_reads >= self.raise_after {
            self.kbps = Some((kbps * RAISE).round());
            self.calm_reads = 0;
            self.since_raise = Some(0);
        }
    }

    fn filled(&mut self, upload: f64) {
        self.filled_reads += 1;
        // A raise that was too much ends at once; a new limit first gets time to work.
        let is_failed_raise = self.since_raise.is_some();
        if !is_failed_raise && self.filled_reads < FILLED_READS {
            return;
        }
        let most = self.kbps.map_or(f64::INFINITY, |kbps| kbps * LOWER);
        self.kbps = Some((upload * SHARE_OF_UPLOAD).min(most).round().max(LEAST_KBPS));
        if is_failed_raise {
            self.raise_after = (self.raise_after * 2).clamp(FAILED_RAISE_AFTER, MOST_RAISE_AFTER);
        }
        self.filled_reads = 0;
        self.calm_reads = 0;
        self.since_raise = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limited() -> ShareLimit {
        let mut limit = ShareLimit::default();
        read(&mut limit, 1_000, 950, 3);
        limit
    }

    fn read(limit: &mut ShareLimit, upload: u32, video: u32, times: usize) -> Option<u32> {
        for _ in 0..times {
            limit.read(upload, video);
        }
        limit.bitrate()
    }

    #[test]
    fn a_share_that_fits_is_left_alone() {
        let mut limit = ShareLimit::default();
        assert_eq!(read(&mut limit, 3_000, 1_700, 20), None);
        // And one that fills the upload for a moment.
        read(&mut limit, 1_000, 950, 2);
        read(&mut limit, 1_000, 300, 1);
        assert_eq!(read(&mut limit, 1_000, 950, 2), None);
    }

    #[test]
    fn there_is_room_beside_one_that_keeps_filling_the_upload() {
        assert_eq!(limited().bitrate(), Some(600_000));
        let mut slow = ShareLimit::default();
        assert_eq!(read(&mut slow, 200, 190, 3), Some(300_000));
    }

    #[test]
    fn it_finds_the_room_of_a_connection_that_got_better() {
        let mut limit = limited();
        for _ in 0..12 {
            let kbps = limit.bitrate().unwrap() / 1_000;
            limit.read(kbps * 8 / 5, kbps);
        }

        assert!(limit.bitrate().unwrap() > 5_000_000);
    }

    #[test]
    fn a_limit_that_is_not_used_is_not_raised() {
        assert_eq!(read(&mut limited(), 1_000, 100, 100), Some(600_000));
    }

    #[test]
    fn it_goes_on_down_but_gives_each_limit_time_to_work() {
        assert_eq!(read(&mut limited(), 1_000, 900, 2), Some(600_000));
        assert_eq!(read(&mut limited(), 1_000, 900, 3), Some(480_000));
        assert_eq!(read(&mut limited(), 1_000, 900, 30), Some(300_000));
    }

    #[test]
    fn it_waits_longer_after_each_raise_that_was_too_much() {
        let mut limit = limited();
        let mut waits = Vec::new();
        for _ in 0..6 {
            let mut reads = 0;
            while limit.bitrate() == Some(600_000) {
                limit.read(1_000, 600);
                reads += 1;
            }
            waits.push(reads);
            limit.read(1_000, 900);
            assert_eq!(limit.bitrate(), Some(600_000));
        }

        assert_eq!(waits, [2, 16, 32, 64, 128, 128]);
    }
}
