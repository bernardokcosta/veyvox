//! What the operator decided about voice.

use std::{
    net::{IpAddr, Ipv4Addr},
    num::NonZeroUsize,
    thread,
};

use anyhow::{Context as _, Result};

/// The first port. One more for each worker follows.
const DEFAULT_PORT: u16 = 50000;
/// More workers than this need more open ports than somebody wants to forward.
const DEFAULT_WORKERS: usize = 4;

/// The settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Where it listens.
    pub address: IpAddr,
    /// The port of the first worker, UDP and TCP.
    pub port: u16,
    /// How many processes carry calls. A call lives in one of them.
    pub workers: u16,
    /// The addresses and names clients reach it at.
    pub public_hosts: Vec<String>,
}

impl Config {
    /// Reads the settings from variables of the environment.
    ///
    /// # Errors
    ///
    /// Fails if one of them makes no sense.
    pub fn from_env(variable: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let set = |name: &str| variable(name).filter(|value| !value.trim().is_empty());

        let cores = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        let workers = match set("MEDIA_WORKERS") {
            Some(value) => value.trim().parse().context("MEDIA_WORKERS")?,
            None => u16::try_from(cores.min(DEFAULT_WORKERS))?,
        };
        let port = match set("MEDIA_PORT") {
            Some(value) => value.trim().parse().context("MEDIA_PORT")?,
            None => DEFAULT_PORT,
        };
        port.checked_add(workers)
            .context("MEDIA_PORT leaves no room for the workers")?;

        Ok(Self {
            address: match set("MEDIA_LISTEN") {
                Some(value) => value.trim().parse().context("MEDIA_LISTEN")?,
                None => Ipv4Addr::UNSPECIFIED.into(),
            },
            port,
            workers: workers.max(1),
            public_hosts: set("MEDIA_PUBLIC_HOST")
                .unwrap_or_default()
                .split(',')
                .map(|host| host.trim().to_owned())
                .filter(|host| !host.is_empty())
                .collect(),
        })
    }

    /// What the worker at a position gets of it: a port of its own.
    pub fn for_worker(&self, index: u16) -> Self {
        Self {
            port: self.port + index,
            workers: 1,
            ..self.clone()
        }
    }

    /// The variables that [`Self::from_env`] reads it from.
    pub fn variables(&self) -> [(&'static str, String); 4] {
        [
            ("MEDIA_PORT", self.port.to_string()),
            ("MEDIA_WORKERS", self.workers.to_string()),
            ("MEDIA_LISTEN", self.address.to_string()),
            ("MEDIA_PUBLIC_HOST", self.public_hosts.join(",")),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(set: &[(&str, &str)]) -> Result<Config> {
        Config::from_env(|name| {
            set.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn several_public_addresses_are_separated_by_commas() {
        let config = read(&[("MEDIA_PUBLIC_HOST", "voice.example.com, 192.0.2.1,")]).unwrap();

        assert_eq!(config.public_hosts, ["voice.example.com", "192.0.2.1"]);
    }

    #[test]
    fn a_worker_reads_the_same_settings_with_a_port_of_its_own() {
        let config = read(&[
            ("MEDIA_PORT", "50000"),
            ("MEDIA_WORKERS", "3"),
            ("MEDIA_LISTEN", "::"),
            ("MEDIA_PUBLIC_HOST", "voice.example.com,192.0.2.1"),
        ])
        .unwrap();

        let variables = config.for_worker(2).variables();
        let of_worker = read(&variables.each_ref().map(|(name, value)| (*name, &**value))).unwrap();

        assert_eq!(
            of_worker,
            Config {
                port: 50002,
                workers: 1,
                ..config
            }
        );
    }

    #[test]
    fn a_port_that_is_no_number_is_refused() {
        assert!(read(&[("MEDIA_PORT", "voice")]).is_err());
        assert!(read(&[("MEDIA_PORT", "65535"), ("MEDIA_WORKERS", "4")]).is_err());
    }
}
