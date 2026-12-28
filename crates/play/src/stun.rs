//! Tells clients which address the internet sees them at, which they need to find a
//! direct way to each other (STUN, RFC 8489). Only for games that may do that; a game
//! whose players do not get through goes through the rooms here.

use std::net::{IpAddr, SocketAddr};

use tokio::net::UdpSocket;

const HEADER: usize = 20;
const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];
const REQUEST: [u8; 2] = [0x00, 0x01];
const ANSWER: [u8; 2] = [0x01, 0x01];
const XOR_MAPPED_ADDRESS: [u8; 2] = [0x00, 0x20];

/// Answers for as long as the program runs.
pub(crate) async fn keep(socket: UdpSocket) {
    let mut buffer = [0; 1500];
    loop {
        // An error is about somebody who is gone, not about the socket.
        let Ok((length, from)) = socket.recv_from(&mut buffer).await else {
            tokio::task::yield_now().await;
            continue;
        };
        if let Some(answer) = answer(&buffer[..length], from) {
            // One that gets lost is asked for again.
            drop(socket.try_send_to(&answer, from));
        }
    }
}

/// The answer to a question about an address. `None` if that is not what it is.
fn answer(question: &[u8], from: SocketAddr) -> Option<Vec<u8>> {
    let header = question.get(..HEADER)?;
    if header[..2] != REQUEST || header[4..8] != COOKIE {
        return None;
    }
    // The cookie and the number of the question.
    let mask = &header[4..HEADER];

    let (family, address) = match from.ip().to_canonical() {
        IpAddr::V4(ip) => (1, ip.octets().to_vec()),
        IpAddr::V6(ip) => (2, ip.octets().to_vec()),
    };
    let value_length = u8::try_from(4 + address.len()).ok()?;

    let mut answer = Vec::with_capacity(HEADER + 4 + usize::from(value_length));
    answer.extend(ANSWER);
    answer.extend([0, 4 + value_length]);
    answer.extend(mask);
    answer.extend(XOR_MAPPED_ADDRESS);
    answer.extend([0, value_length, 0, family]);
    let port = from.port().to_be_bytes();
    answer.extend(port.iter().zip(mask).map(|(byte, mask)| byte ^ mask));
    answer.extend(address.iter().zip(mask).map(|(byte, mask)| byte ^ mask));
    Some(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A question with the number of the test vectors in RFC 5769.
    const QUESTION: [u8; HEADER] = [
        0x00, 0x01, 0x00, 0x00, 0x21, 0x12, 0xa4, 0x42, 0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6,
        0x86, 0xfa, 0x87, 0xdf, 0xae,
    ];

    #[test]
    fn an_ipv4_address_is_told_as_in_the_standard() {
        // Section 2.2 of RFC 5769.
        let expected = [
            0x00, 0x20, 0x00, 0x08, 0x00, 0x01, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43,
        ];

        for from in ["192.0.2.1:32853", "[::ffff:192.0.2.1]:32853"] {
            let answer = answer(&QUESTION, from.parse().unwrap()).unwrap();

            assert_eq!(answer[..4], [0x01, 0x01, 0x00, 0x0c]);
            assert_eq!(answer[4..HEADER], QUESTION[4..]);
            assert_eq!(answer[HEADER..], expected);
        }
    }

    #[test]
    fn an_ipv6_address_is_told_as_in_the_standard() {
        // Section 2.3 of RFC 5769.
        let expected = [
            0x00, 0x20, 0x00, 0x14, 0x00, 0x02, 0xa1, 0x47, 0x01, 0x13, 0xa9, 0xfa, 0xa5, 0xd3,
            0xf1, 0x79, 0xbc, 0x25, 0xf4, 0xb5, 0xbe, 0xd2, 0xb9, 0xd9,
        ];
        let from = "[2001:db8:1234:5678:11:2233:4455:6677]:32853";

        let answer = answer(&QUESTION, from.parse().unwrap()).unwrap();

        assert_eq!(answer[HEADER..], expected);
    }

    #[test]
    fn everything_else_gets_no_answer() {
        let from = "192.0.2.1:32853".parse().unwrap();
        let mut other_cookie = QUESTION;
        other_cookie[4] = 0;
        let mut an_answer = QUESTION;
        an_answer[0] = 1;

        assert_eq!(answer(&QUESTION[..19], from), None);
        assert_eq!(answer(&other_cookie, from), None);
        assert_eq!(answer(&an_answer, from), None);
        assert_eq!(answer(&[], from), None);
    }
}
