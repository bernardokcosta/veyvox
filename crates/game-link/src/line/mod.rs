//! One connection, or the attempt to make one, on a computer and in a browser.

#[cfg_attr(target_arch = "wasm32", path = "page.rs")]
#[cfg_attr(not(target_arch = "wasm32"), path = "computer.rs")]
mod network;

use veyvox_pages::realtime::Way;

pub(crate) use self::network::Line;
pub use self::network::has_direct_way;

/// What arrived and nobody looked at yet. Behind that the network waits.
const ARRIVED: usize = 256;
/// Reliable messages that wait to be written, in bytes. Behind that the connection is as good
/// as gone.
const MOST_WAITING: usize = 1024 * 1024;
/// What may wait on a WebSocket before fast messages are dropped, in bytes.
const MOST_RELAY_WAITING: usize = 8 * 1024;

/// The ways, as the server names them on a WebSocket.
const FAST: u8 = 0;
const RELIABLE: u8 = 1;

/// What happens on a connection.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// It is there.
    Connected,
    /// Something arrived.
    Received(Vec<u8>, Way),
    /// It is over, or did not come about.
    Ended,
}

/// A message as it goes over a WebSocket.
fn relayed(message: &[u8], way: Way) -> Vec<u8> {
    let first = match way {
        Way::Fast => FAST,
        Way::Reliable => RELIABLE,
    };
    [&[first], message].concat()
}

/// The message in what came over a WebSocket. `None` if there is nothing in it.
fn read_relayed(bytes: &[u8]) -> Option<Step> {
    let (first, rest) = bytes.split_first()?;
    let way = if *first == FAST {
        Way::Fast
    } else {
        Way::Reliable
    };
    Some(Step::Received(rest.to_vec(), way))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_keeps_its_way_through_the_server() {
        for way in [Way::Fast, Way::Reliable] {
            let sent = relayed(b"up", way);
            let expected = Step::Received(b"up".to_vec(), way);
            assert_eq!(read_relayed(&sent), Some(expected));
        }
        assert_eq!(read_relayed(&[]), None);
    }
}
