//! Where clients reach this program.

use std::{
    net::{IpAddr, Ipv4Addr, UdpSocket},
    sync::Arc,
    time::Duration,
};

use tokio::{net::lookup_host, sync::Mutex, time::Instant};

/// How long the address of a name is trusted. At home it may change at any time.
const TRUSTED: Duration = Duration::from_mins(1);

/// The addresses, from names that are looked up again now and then. Cheap to clone;
/// all clones are the same.
#[derive(Clone)]
pub struct Addresses {
    hosts: Arc<[String]>,
    known: Arc<Mutex<Option<Known>>>,
}

struct Known {
    at: Instant,
    addresses: Arc<[String]>,
}

impl Addresses {
    pub fn new(hosts: &[String]) -> Self {
        if hosts.is_empty() {
            tracing::warn!(
                "MEDIA_PUBLIC_HOST is not set, so voice works on this computer and in its network only"
            );
        }
        Self {
            hosts: hosts.into(),
            known: Arc::default(),
        }
    }

    pub async fn get(&self) -> Arc<[String]> {
        let mut known = self.known.lock().await;
        if let Some(known) = &*known
            && known.at.elapsed() < TRUSTED
        {
            return Arc::clone(&known.addresses);
        }

        let found = self.look_up().await;
        match &*known {
            // A name that cannot be looked up for a moment is not a reason to forget it.
            Some(known) if found.is_empty() => Arc::clone(&known.addresses),
            _ => {
                *known = Some(Known {
                    at: Instant::now(),
                    addresses: Arc::clone(&found),
                });
                found
            }
        }
    }

    async fn look_up(&self) -> Arc<[String]> {
        if self.hosts.is_empty() {
            return own_addresses();
        }

        let mut addresses = Vec::new();
        for host in &*self.hosts {
            match lookup_host((host.as_str(), 0)).await {
                Ok(found) => {
                    addresses.extend(found.map(|address| address.ip()).filter(IpAddr::is_ipv4));
                }
                Err(error) => {
                    tracing::error!(%host, %error, "the address of MEDIA_PUBLIC_HOST is unknown");
                }
            }
        }
        addresses.iter().map(IpAddr::to_string).collect()
    }
}

/// The address in the local network, and this computer itself.
fn own_addresses() -> Arc<[String]> {
    // Nothing is sent: this only asks which way a packet would leave.
    let local = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| {
            socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
            socket.local_addr()
        })
        .ok()
        .map(|address| address.ip());

    local
        .into_iter()
        .chain([Ipv4Addr::LOCALHOST.into()])
        .map(|address: IpAddr| address.to_string())
        .collect()
}
