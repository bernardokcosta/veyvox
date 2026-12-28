//! Which addresses are of the public network.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether an address belongs to a machine that anybody can reach. All others are
/// behind the firewall of whoever runs this instance, or are the machine itself: a
/// link in a message must not make the server ask them something.
pub(super) fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();

    !(address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || address.is_multicast()
        || address.is_documentation()
        // This network, and what will never be given to anybody.
        || a == 0
        || a >= 240
        // Shared by the customers of a provider.
        || (a == 100 && (64..128).contains(&b))
        // For protocols and for measurements.
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19)))
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    if let Some(inside) = v4_inside(address) {
        return is_public_v4(inside);
    }

    let [first, second, ..] = address.segments();
    !(address.is_loopback()
        || address.is_unspecified()
        || address.is_multicast()
        || address.is_unique_local()
        || address.is_unicast_link_local()
        // The private range before there was the one of today.
        || first & 0xffc0 == 0xfec0
        // Documentation and Teredo, which has the address of a machine behind a router.
        || (first == 0x2001 && matches!(second, 0x0db8 | 0))
        // Translated by the own network.
        || (first == 0x0064 && second == 0xff9b))
}

/// The older address that a new one stands for: a packet for one ends up at the other.
fn v4_inside(address: Ipv6Addr) -> Option<Ipv4Addr> {
    let segments = address.segments();
    let from = |high: u16, low: u16| {
        let [a, b] = high.to_be_bytes();
        let [c, d] = low.to_be_bytes();
        Ipv4Addr::new(a, b, c, d)
    };

    match segments {
        // Mapped, and the older form that has no mark.
        [0, 0, 0, 0, 0, mark, high, low]
            if mark == 0xffff || (mark == 0 && (high != 0 || low > 1)) =>
        {
            Some(from(high, low))
        }
        // Translated by a provider, and 6to4.
        [0x0064, 0xff9b, 0, 0, 0, 0, high, low] | [0x2002, high, low, ..] => Some(from(high, low)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::loopback("127.0.0.1")]
    #[case::all_of_loopback("127.255.255.254")]
    #[case::unspecified("0.0.0.0")]
    #[case::this_network("0.1.2.3")]
    #[case::private_10("10.0.0.1")]
    #[case::private_172("172.16.0.1")]
    #[case::private_172_end("172.31.255.255")]
    #[case::private_192("192.168.1.1")]
    #[case::metadata_of_a_cloud("169.254.169.254")]
    #[case::provider("100.64.0.1")]
    #[case::provider_end("100.127.255.255")]
    #[case::protocols("192.0.0.1")]
    #[case::documentation("192.0.2.1")]
    #[case::measurements("198.18.0.1")]
    #[case::multicast("224.0.0.1")]
    #[case::broadcast("255.255.255.255")]
    #[case::loopback_6("::1")]
    #[case::unspecified_6("::")]
    #[case::unique_local("fc00::1")]
    #[case::unique_local_too("fd12:3456::1")]
    #[case::link_local("fe80::1")]
    #[case::link_local_end("febf:ffff::1")]
    #[case::site_local("fec0::1")]
    #[case::multicast_6("ff02::1")]
    #[case::mapped_loopback("::ffff:127.0.0.1")]
    #[case::mapped_private("::ffff:a00:1")]
    #[case::mapped_metadata("::ffff:a9fe:a9fe")]
    #[case::mapped_low("::ffff:0:1")]
    #[case::compatible("::10.0.0.1")]
    #[case::translated("64:ff9b::10.0.0.1")]
    #[case::translated_by_the_own_network("64:ff9b:1::8.8.8.8")]
    #[case::six_to_four("2002:a00:1::1")]
    #[case::teredo("2001::1")]
    #[case::documentation_6("2001:db8::1")]
    fn an_address_of_the_own_network_is_not_public(#[case] address: &str) {
        assert!(!is_public(address.parse().unwrap()));
    }

    #[rstest]
    #[case("8.8.8.8")]
    #[case::just_below_private("172.15.255.255")]
    #[case::just_above_private("172.32.0.1")]
    #[case::just_above_the_provider("100.128.0.1")]
    #[case("2606:4700::1111")]
    #[case::mapped("::ffff:808:808")]
    #[case::translated("64:ff9b::8.8.8.8")]
    #[case::six_to_four("2002:808:808::1")]
    fn an_address_of_the_internet_is_public(#[case] address: &str) {
        assert!(is_public(address.parse().unwrap()));
    }
}
