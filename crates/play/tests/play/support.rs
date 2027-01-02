//! A server, and players who connect to it.

use std::{net::Ipv4Addr, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use bytes::Bytes;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream, duplex},
    net::TcpStream,
    task::JoinHandle,
    time::timeout,
};
use veyvox_domain::ids::UserId;
use veyvox_play::Config;
use veyvox_protocol::play::{Arena, FromPlay, Roster, Simulation, ToPlay};
use wtransport::{ClientConfig, Connection, Endpoint, RecvStream, SendStream, tls::Sha256Digest};

/// Nothing here takes that long unless it never comes.
const PATIENCE: Duration = Duration::from_secs(10);

pub const FAST: u8 = 0;
pub const RELIABLE: u8 = 1;

/// The question of the server how far away somebody is. It comes again and again, and
/// tests hear it only if they want to.
pub const PING: u8 = 0;

/// The program as the server sees it.
pub struct Play {
    orders: DuplexStream,
    news: DuplexStream,
    port: u16,
    relay_port: u16,
    certificate: Sha256Digest,
    task: JoinHandle<()>,
}

impl Drop for Play {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Play {
    pub async fn start() -> Self {
        let (orders, theirs) = duplex(64 * 1024);
        let (mut news, ours) = duplex(64 * 1024);
        let config = Config {
            port: 0,
            address: Some(Ipv4Addr::LOCALHOST.into()),
        };
        let task = tokio::spawn(async move {
            veyvox_play::run(config, theirs, ours).await.unwrap();
        });

        let Some(FromPlay::Started {
            port,
            relay_port,
            certificate,
        }) = veyvox_link::read(&mut news).await.unwrap()
        else {
            panic!("it did not start")
        };
        let certificate: [u8; 32] = STANDARD.decode(certificate).unwrap().try_into().unwrap();
        Self {
            orders,
            news,
            port,
            relay_port,
            certificate: Sha256Digest::new(certificate),
            task,
        }
    }

    pub async fn tell(&mut self, order: ToPlay) {
        veyvox_link::write(&mut self.orders, &order).await.unwrap();
    }

    pub async fn open(&mut self, arena: Arena, simulation: Option<Simulation>) {
        self.tell(ToPlay::Open { arena, simulation }).await;
    }

    /// What it tells the server next.
    pub async fn news(&mut self) -> FromPlay {
        timeout(PATIENCE, veyvox_link::read(&mut self.news))
            .await
            .expect("it says nothing")
            .unwrap()
            .unwrap()
    }

    /// A ticket for somebody.
    pub async fn admit(&mut self, arena: Arena, player: u64) -> String {
        let ticket = format!("ticket-{arena}-{player}");
        self.tell(ToPlay::Admit {
            arena,
            ticket: ticket.clone(),
            player: user(player),
        })
        .await;
        ticket
    }

    /// Connects over QUIC.
    pub async fn try_enter(&self, ticket: &str) -> Option<Player> {
        let config = ClientConfig::builder()
            .with_bind_default()
            .with_server_certificate_hashes([self.certificate.clone()])
            .build();
        let address = format!("https://127.0.0.1:{}/{ticket}", self.port);

        // An order takes a moment to arrive.
        tokio::time::sleep(Duration::from_millis(20)).await;
        let connection = Endpoint::client(config)
            .unwrap()
            .connect(address)
            .await
            .ok()?;
        let (sink, source) = connection.accept_bi().await.ok()?;
        Some(Player {
            connection,
            sink,
            source,
        })
    }

    /// Lets somebody in who connects over QUIC.
    pub async fn enter(&mut self, arena: Arena, player: u64) -> Player {
        let ticket = self.admit(arena, player).await;
        self.try_enter(&ticket).await.expect("they cannot enter")
    }

    /// Lets somebody in whose messages the server hands on.
    pub async fn enter_relayed(&mut self, arena: Arena, player: u64) -> Relayed {
        let ticket = self.admit(arena, player).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.relay_port))
            .await
            .unwrap();
        write_frame(&mut stream, ticket.as_bytes()).await;
        Relayed(stream)
    }
}

pub fn user(id: u64) -> UserId {
    id.to_string().parse().unwrap()
}

async fn write_frame(sink: &mut (impl tokio::io::AsyncWrite + Unpin), frame: &[u8]) {
    sink.write_u32_le(u32::try_from(frame.len()).unwrap())
        .await
        .unwrap();
    sink.write_all(frame).await.unwrap();
}

async fn read_frame(source: &mut (impl tokio::io::AsyncRead + Unpin)) -> Option<Vec<u8>> {
    timeout(PATIENCE, async {
        let length = source.read_u32_le().await.ok()?;
        let mut frame = vec![0; usize::try_from(length).unwrap()];
        source.read_exact(&mut frame).await.ok()?;
        Some(frame)
    })
    .await
    .expect("nothing comes")
}

/// Somebody on QUIC.
pub struct Player {
    connection: Connection,
    sink: SendStream,
    source: RecvStream,
}

impl Player {
    /// The next reliable message.
    pub async fn read(&mut self) -> Option<Vec<u8>> {
        read_frame(&mut self.source).await
    }

    /// Who is there, once that says something new.
    pub async fn roster(&mut self) -> Roster {
        let message = self.read().await.expect("they are gone");
        assert_eq!(message[0], 2, "no list of players: {message:?}");
        serde_json::from_slice(&message[1..]).unwrap()
    }

    /// Sends a reliable message.
    pub async fn write(&mut self, message: &[u8]) {
        write_frame(&mut self.sink, message).await;
    }

    pub fn send(&self, message: &[u8]) {
        self.connection.send_datagram(message).unwrap();
    }

    /// The next fast message that is no question of the server.
    pub async fn receive(&self) -> Bytes {
        loop {
            let message = self.receive_any().await;
            if message[0] != PING {
                return message;
            }
        }
    }

    /// The next fast message.
    pub async fn receive_any(&self) -> Bytes {
        timeout(PATIENCE, self.connection.receive_datagram())
            .await
            .expect("nothing comes")
            .expect("they are gone")
            .payload()
    }

    /// The next message, whichever way it comes.
    pub async fn hear(&mut self) -> Vec<u8> {
        loop {
            let message = tokio::select! {
                datagram = self.connection.receive_datagram() => datagram.unwrap().payload().to_vec(),
                message = read_frame(&mut self.source) => message.unwrap(),
            };
            if message[0] != PING {
                return message;
            }
        }
    }

    /// Waits until the server ends the connection.
    pub async fn end(&self) {
        timeout(PATIENCE, self.connection.closed())
            .await
            .expect("they are still there");
    }
}

/// Somebody whose messages the server hands on.
pub struct Relayed(TcpStream);

impl Relayed {
    pub async fn send(&mut self, way: u8, message: &[u8]) {
        write_frame(&mut self.0, &[&[way], message].concat()).await;
    }

    /// The next message that is no question of the server, with its way in front.
    pub async fn receive(&mut self) -> Vec<u8> {
        loop {
            let message = self.receive_any().await;
            if message[1] != PING {
                return message;
            }
        }
    }

    /// The next message, with its way in front.
    pub async fn receive_any(&mut self) -> Vec<u8> {
        read_frame(&mut self.0).await.expect("they are gone")
    }
}
