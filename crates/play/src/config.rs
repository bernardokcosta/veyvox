//! What the operator decided about games.

use std::net::{IpAddr, SocketAddr};

use anyhow::{Context as _, Result};

/// Nothing else of Veyvox uses it, and it is not one that networks treat specially.
const DEFAULT_PORT: u16 = 7777;
const DEFAULT_STUN_PORT: u16 = 7778;

/// The settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// The UDP port players connect to. 0 takes a free one.
    pub port: u16,
    /// The UDP port that tells players their address, for games that may connect them
    /// directly. 0 takes a free one.
    pub stun_port: u16,
    /// Where it listens. `None` is everywhere.
    pub address: Option<IpAddr>,
}

impl Config {
    /// Reads the settings from variables of the environment.
    ///
    /// # Errors
    ///
    /// Fails if one of them makes no sense.
    pub fn from_env(variable: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let set = |name: &str| variable(name).filter(|value| !value.trim().is_empty());

        let port = |name: &'static str, usual| match set(name) {
            Some(value) => value.trim().parse().context(name),
            None => Ok(usual),
        };

        Ok(Self {
            port: port("GAME_PORT", DEFAULT_PORT)?,
            stun_port: port("GAME_STUN_PORT", DEFAULT_STUN_PORT)?,
            address: set("GAME_LISTEN")
                .map(|value| value.trim().parse().context("GAME_LISTEN"))
                .transpose()?,
        })
    }

    /// Where it listens on UDP, best first: a computer without IPv6 takes the second.
    pub(crate) fn addresses(self, port: u16) -> Vec<SocketAddr> {
        use std::net::{Ipv4Addr, Ipv6Addr};

        self.address.map_or_else(
            || {
                vec![
                    (Ipv6Addr::UNSPECIFIED, port).into(),
                    (Ipv4Addr::UNSPECIFIED, port).into(),
                ]
            },
            |address| vec![(address, port).into()],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_settings_it_listens_everywhere() {
        let config = Config::from_env(|_| None).unwrap();

        assert_eq!((config.port, config.stun_port), (7777, 7778));
        assert_eq!(config.addresses(7777).len(), 2);
    }

    #[test]
    fn a_wrong_setting_is_named() {
        let error = Config::from_env(|name| (name == "GAME_PORT").then(|| "games".to_owned()));

        assert_eq!(error.unwrap_err().to_string(), "GAME_PORT");
    }
}
