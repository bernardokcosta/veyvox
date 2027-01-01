//! Lets players in from the internet, over QUIC. Nobody gets further than the door
//! without a ticket.

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use tokio::{
    sync::{Semaphore, mpsc},
    time::{sleep, timeout},
};
use veyvox_domain::ids::UserId;
use veyvox_link::steady::SteadyFactory;
use veyvox_protocol::play::FromPlay;
use wtransport::{
    Connection, Endpoint, Identity, RecvStream, SendStream, ServerConfig,
    config::QuicTransportConfig,
    endpoint::{IncomingSession, endpoint_side::Server},
};

use crate::{
    config::Config,
    connection::{self, Voice, read_frame, write_frame},
    pace::Pace,
    room::{Fast, Room},
    rooms::Rooms,
};

/// Browsers take a certificate by its fingerprint only if it lasts two weeks or less.
/// A new one long before that, also for clocks that are wrong.
const NEW_CERTIFICATE: Duration = Duration::from_hours(4 * 24);
/// Connections that are being made at the same time.
const AT_THE_DOOR: usize = 256;
/// From here on, whoever comes has to prove first that their address is theirs. It
/// costs them a round trip, so not always.
const CROWDED: usize = AT_THE_DOOR / 4;
/// How long somebody may take to come in.
const PATIENCE: Duration = Duration::from_secs(10);
/// Without a sign of life for this long, somebody is gone.
const SILENCE: Duration = Duration::from_secs(10);
const SIGN_OF_LIFE: Duration = Duration::from_secs(2);
/// Datagrams that wait for the window, in bytes. The oldest makes room: by the time it
/// went out, nobody would need it.
const DATAGRAMS_WAITING: usize = 8 * 1024;

/// The open door.
pub(crate) struct Door {
    endpoint: Endpoint<Server>,
    address: SocketAddr,
}

impl Door {
    /// Opens it. Also gives the fingerprint of its certificate.
    pub(crate) fn open(config: Config) -> Result<(Self, String)> {
        let mut last = None;
        for address in config.addresses() {
            let (settings, certificate) = settings(address)?;
            match Endpoint::server(settings) {
                Ok(endpoint) => {
                    let address = endpoint.local_addr()?;
                    return Ok((Self { endpoint, address }, certificate));
                }
                Err(error) => last = Some(error),
            }
        }
        let error = last.context("nowhere to listen")?;
        Err(error).with_context(|| format!("cannot listen on UDP port {}", config.port))
    }

    pub(crate) fn port(&self) -> u16 {
        self.address.port()
    }

    /// Lets people in for as long as the program runs.
    pub(crate) async fn keep(self, rooms: Arc<Rooms>, events: mpsc::Sender<FromPlay>) {
        let places = Arc::new(Semaphore::new(AT_THE_DOOR));
        let mut renew = std::pin::pin!(sleep(NEW_CERTIFICATE));

        loop {
            tokio::select! {
                incoming = self.endpoint.accept() => {
                    if !incoming.remote_address_validated()
                        && places.available_permits() < AT_THE_DOOR - CROWDED
                    {
                        incoming.retry();
                        continue;
                    }
                    let Ok(place) = places.clone().try_acquire_owned() else {
                        incoming.refuse();
                        continue;
                    };
                    let rooms = rooms.clone();
                    tokio::spawn(async move {
                        let entered = timeout(PATIENCE, enter(incoming, &rooms)).await;
                        drop(place);
                        if let Ok(Some((connection, room, player))) = entered {
                            attend(connection, &room, player).await;
                        }
                    });
                }
                () = &mut renew => {
                    renew.set(sleep(NEW_CERTIFICATE));
                    match self.renew() {
                        Ok(certificate) => {
                            drop(events.send(FromPlay::Certificate { certificate }).await);
                        }
                        Err(error) => tracing::error!(%error, "no new certificate"),
                    }
                }
            }
        }
    }

    fn renew(&self) -> Result<String> {
        let (settings, certificate) = settings(self.address)?;
        self.endpoint.reload_config(settings, false)?;
        Ok(certificate)
    }
}

fn settings(address: SocketAddr) -> Result<(ServerConfig, String)> {
    let identity = Identity::self_signed(["localhost"])?;
    let certificate = identity
        .certificate_chain()
        .as_slice()
        .first()
        .context("no certificate")?
        .hash();

    let mut transport = QuicTransportConfig::default();
    transport
        .congestion_controller_factory(Arc::new(SteadyFactory))
        .datagram_send_buffer_size(DATAGRAMS_WAITING)
        .keep_alive_interval(Some(SIGN_OF_LIFE))
        .max_idle_timeout(Some(SILENCE.try_into()?));

    let builder = ServerConfig::builder();
    let builder = match address.ip() {
        IpAddr::V6(ip) if ip.is_unspecified() => builder.with_bind_default(address.port()),
        _ => builder.with_bind_address(address),
    };
    let settings = builder.with_custom_transport(identity, transport).build();
    Ok((settings, STANDARD.encode(certificate.as_ref())))
}

/// Somebody shows their ticket: the path of the address they connect to.
async fn enter(
    incoming: IncomingSession,
    rooms: &Rooms,
) -> Option<(Connection, Arc<Room>, UserId)> {
    let request = incoming.await.ok()?;
    let Some((room, player)) = rooms.redeem(request.path().trim_start_matches('/')) else {
        request.forbidden().await;
        return None;
    };
    let connection = request.accept().await.ok()?;
    Some((connection, room, player))
}

/// Stays with a player until they go.
async fn attend(connection: Connection, room: &Room, player: UserId) {
    let Ok(opening) = connection.open_bi().await else {
        return;
    };
    let Ok((sink, source)) = opening.await else {
        return;
    };

    let (link, waiting) = connection::link(Fast::Datagrams(connection.clone()));
    let Some(seat) = room.enter(player, link.clone()) else {
        connection.close(0_u32.into(), b"full");
        return;
    };
    let voice = Voice {
        room,
        seat,
        link: &link,
    };

    tokio::select! {
        () = link.end.notified() => {}
        () = hear_datagrams(&connection, &voice) => {}
        () = hear_stream(source, &voice) => {}
        () = voice.measure() => {}
        () = write_stream(sink, waiting) => {}
    }
    room.lose(player, &link);
    connection.close(0_u32.into(), b"");
}

async fn hear_datagrams(connection: &Connection, voice: &Voice<'_>) {
    let mut pace = Pace::new(Instant::now());
    while let Ok(datagram) = connection.receive_datagram().await {
        voice.say_fast(datagram.payload(), &mut pace);
    }
}

async fn hear_stream(mut source: RecvStream, voice: &Voice<'_>) {
    let mut pace = Pace::new(Instant::now());
    while let Ok(Some(frame)) = read_frame(&mut source).await {
        if voice.say_reliable(frame, &mut pace).await.is_err() {
            return;
        }
    }
}

async fn write_stream(mut sink: SendStream, mut waiting: mpsc::Receiver<bytes::Bytes>) {
    while let Some(message) = waiting.recv().await {
        if write_frame(&mut sink, &message).await.is_err() {
            return;
        }
    }
}
