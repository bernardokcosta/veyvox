//! Where a request comes from, as far as it can be believed.

use std::{
    fmt,
    net::{IpAddr, Ipv6Addr},
};

use axum::http::HeaderMap;

/// The address a request came from, for limits. IPv6 addresses count by network,
/// because one customer has a whole one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Client(IpAddr);

impl fmt::Display for Client {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl From<IpAddr> for Client {
    fn from(address: IpAddr) -> Self {
        Self(match address.to_canonical() {
            IpAddr::V6(address) => {
                Ipv6Addr::from_bits(address.to_bits() & (u128::MAX << 64)).into()
            }
            v4 @ IpAddr::V4(_) => v4,
        })
    }
}

/// Which proxies in front of the server are believed when they say who asked.
#[derive(Debug, Clone, Default)]
pub struct TrustedProxies {
    hops: usize,
    /// Any address, if there are none.
    networks: Vec<Network>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Network {
    address: IpAddr,
    prefix: u32,
}

/// Something that is not the address of a proxy.
#[derive(Debug, thiserror::Error)]
#[error("{0:?} is neither an address nor a network such as 192.0.2.0/24")]
pub struct BadProxy(String);

impl TrustedProxies {
    /// Believes the nearest `hops` proxies, and only those in `addresses` if given.
    ///
    /// # Errors
    ///
    /// Fails if one of the addresses is none.
    pub fn new(hops: usize, addresses: Option<&str>) -> Result<Self, BadProxy> {
        let networks = addresses
            .into_iter()
            .flat_map(|addresses| addresses.split(','))
            .map(|rule| Network::parse(rule.trim()).ok_or_else(|| BadProxy(rule.trim().to_owned())))
            .collect::<Result<_, _>>()?;
        Ok(Self { hops, networks })
    }

    /// Who sent a request that arrived from `peer`: the first address, seen from
    /// here, that is not one of the proxies.
    #[must_use]
    pub fn client(&self, peer: IpAddr, headers: &HeaderMap) -> Client {
        let forwarded: Vec<&str> = headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .collect();

        let mut address = peer.to_canonical();
        for (hop, next) in forwarded.iter().rev().enumerate() {
            if hop >= self.hops || !self.is_proxy(address) {
                break;
            }
            let Ok(next) = next.trim().parse::<IpAddr>() else {
                break;
            };
            address = next.to_canonical();
        }
        address.into()
    }

    fn is_proxy(&self, address: IpAddr) -> bool {
        self.networks.is_empty()
            || self
                .networks
                .iter()
                .any(|network| network.contains(address))
    }
}

impl Network {
    fn parse(rule: &str) -> Option<Self> {
        let (address, prefix) = rule
            .split_once('/')
            .map_or((rule, None), |(address, prefix)| (address, Some(prefix)));
        let address: IpAddr = address.parse().ok()?;
        let longest = if address.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.map_or(Some(longest), |prefix| prefix.parse().ok())?;
        if !(1..=longest).contains(&prefix) {
            return None;
        }

        match address.to_canonical() {
            mapped if mapped.is_ipv4() == address.is_ipv4() => Some(Self { address, prefix }),
            mapped => Some(Self {
                address: mapped,
                prefix: prefix.checked_sub(96).filter(|prefix| *prefix > 0)?,
            }),
        }
    }

    fn contains(self, address: IpAddr) -> bool {
        match (self.address, address) {
            (IpAddr::V4(own), IpAddr::V4(other)) => {
                (own.to_bits() ^ other.to_bits()) >> (32 - self.prefix) == 0
            }
            (IpAddr::V6(own), IpAddr::V6(other)) => {
                (own.to_bits() ^ other.to_bits()) >> (128 - self.prefix) == 0
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const PROXY: &str = "10.0.0.1";

    #[rstest]
    #[case::nobody_in_between(0, None, "192.0.2.1", "192.0.2.9", "192.0.2.9")]
    #[case::one_proxy(1, None, "192.0.2.1", PROXY, "192.0.2.1")]
    #[case::a_forged_entry(1, None, "203.0.113.5, 192.0.2.1", PROXY, "192.0.2.1")]
    #[case::two_proxies(2, None, "203.0.113.5, 192.0.2.1", PROXY, "203.0.113.5")]
    #[case::a_named_proxy(1, Some("10.0.0.0/8"), "192.0.2.1", PROXY, "192.0.2.1")]
    #[case::a_stranger_in_its_place(1, Some("10.0.0.0/8"), "192.0.2.1", "192.0.2.9", "192.0.2.9")]
    #[case::a_mapped_peer(1, Some("10.0.0.1"), "192.0.2.1", "::ffff:10.0.0.1", "192.0.2.1")]
    #[case::nonsense(1, None, "unknown", PROXY, PROXY)]
    fn the_client_is_the_first_who_is_no_proxy(
        #[case] hops: usize,
        #[case] addresses: Option<&str>,
        #[case] forwarded: &str,
        #[case] peer: &str,
        #[case] expected: &str,
    ) {
        let headers = HeaderMap::from_iter([(
            "x-forwarded-for".parse().unwrap(),
            forwarded.parse().unwrap(),
        )]);

        let client = TrustedProxies::new(hops, addresses)
            .unwrap()
            .client(peer.parse().unwrap(), &headers);

        assert_eq!(client.to_string(), expected);
    }

    #[rstest]
    #[case("0.0.0.0/0")]
    #[case("10.0.0.0/33")]
    #[case("proxy.example.com")]
    #[case("::ffff:10.0.0.0/96")]
    #[case("")]
    fn a_rule_that_trusts_everybody_or_nothing_is_refused(#[case] rule: &str) {
        assert!(TrustedProxies::new(1, Some(rule)).is_err());
    }

    #[test]
    fn addresses_of_one_ipv6_network_are_one_client() {
        let client = |address: &str| Client::from(address.parse::<IpAddr>().unwrap());

        assert_eq!(client("2001:db8:0:1::5"), client("2001:db8:0:1:ffff::1"));
        assert_ne!(client("2001:db8:0:1::5"), client("2001:db8:0:2::5"));
    }
}
