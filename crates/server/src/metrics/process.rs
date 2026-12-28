//! What the system knows about this program. Only Linux says it in files; elsewhere
//! these numbers are left out.

use std::fs;

/// What the system counts time in for programs, on everything Linux runs on.
const TICKS_PER_SECOND: f64 = 100.0;
const KIBIBYTE: u64 = 1024;

/// Seconds of all processors that were spent on this program.
pub fn cpu_seconds() -> Option<f64> {
    ticks(&fs::read_to_string("/proc/self/stat").ok()?)
        .map(|ticks| f64::from(ticks) / TICKS_PER_SECOND)
}

/// Memory it has.
pub fn resident_bytes() -> Option<u64> {
    resident(&fs::read_to_string("/proc/self/status").ok()?)
}

/// User and system time in `/proc/self/stat`: the 14th and 15th field. The second is
/// the name of the program in brackets, which can have spaces.
fn ticks(stat: &str) -> Option<u32> {
    let (_, fields) = stat.rsplit_once(')')?;
    let mut fields = fields.split_whitespace().skip(11);
    let mut next = || fields.next()?.parse::<u32>().ok();
    Some(next()? + next()?)
}

fn resident(status: &str) -> Option<u64> {
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    let kibibytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(kibibytes * KIBIBYTE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_is_found_behind_a_strange_name() {
        let stat = "7 (a) b) S 1 7 7 0 -1 4194560 900 0 3 0 250 50 0 0 20 0 9 0 100 1 1";

        assert_eq!(ticks(stat), Some(300));
        assert_eq!(ticks(""), None);
    }

    #[test]
    fn the_memory_is_read_in_bytes() {
        assert_eq!(resident("Name:\tveyvox\nVmRSS:\t   12 kB\n"), Some(12_288));
        assert_eq!(resident("Name:\tveyvox\n"), None);
    }
}
