//! A whole server on a port of its own, and people who use it.

use std::{net::SocketAddr, time::Duration};

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};
use veyvox::{Server, config::Config, router};
use veyvox_protocol::ServerEvent;
use veyvox_services::{App, Settings};
use veyvox_store::{Options, Store, StoreError};

/// How long something may take before a test gives up.
const PATIENCE: Duration = Duration::from_secs(10);

pub struct TestServer {
    pub address: SocketAddr,
    pub app: App,
    pub server: Server,
    pub directory: TempDir,
}

/// An answer of the server.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub headers: String,
    pub text: String,
}

impl Answer {
    /// The body, which has to be JSON.
    #[track_caller]
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("no JSON: {self:?}"))
    }

    /// The body of a success.
    #[track_caller]
    pub fn ok(&self) -> Value {
        assert!((200..300).contains(&self.status), "refused: {self:?}");
        self.json()
    }

    /// The status and code of a refusal.
    #[track_caller]
    pub fn refusal(&self) -> (u16, String) {
        assert!(self.status >= 400, "not refused: {self:?}");
        (
            self.status,
            self.json()["code"].as_str().unwrap_or_default().to_owned(),
        )
    }
}

/// Somebody with an account.
#[derive(Debug, Clone)]
pub struct Person {
    pub address: SocketAddr,
    pub id: String,
    pub token: String,
}

impl TestServer {
    pub async fn start() -> Self {
        Self::start_with(|_| {}).await
    }

    /// Starts one after `change` made its settings what the test needs.
    pub async fn start_with(change: impl FnOnce(&mut Config)) -> Self {
        let directory = TempDir::new().unwrap();
        let mut config = Config::from_env(|name| match name {
            "JWT_SECRET" => Some("0123456789abcdef0123456789abcdef".to_owned()),
            "DB_PATH" => Some(directory.path().join("veyvox.db").display().to_string()),
            "VEYVOX_WEB_DIR" => Some(directory.path().join("web").display().to_string()),
            "UPLOAD_DIR" => Some(directory.path().join("uploads").display().to_string()),
            "UPDATER_DIR" => Some(directory.path().join("updater").display().to_string()),
            _ => None,
        })
        .unwrap();
        config.settings = Settings {
            password_cost: 4,
            ..config.settings
        };
        config.disable_rate_limits = true;
        change(&mut config);

        let store = Store::open(&config.database, &Options::default()).unwrap();
        let app = App::open(store, config.settings.clone()).await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = Server::new(app.clone(), config);
        let service = router(server.clone()).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, service).await });

        Self {
            address,
            app,
            server,
            directory,
        }
    }

    /// Signs somebody up. The first one administers the instance.
    pub async fn person(&self, name: &str) -> Person {
        let answer = request(
            self.address,
            "POST",
            "/api/auth/register",
            None,
            Some(&json!({
                "username": name, "password": "password123", "acceptedTerms": { "veyvox": 1 },
            })),
        )
        .await
        .ok();
        Person {
            address: self.address,
            id: answer["user"]["id"].as_str().unwrap().to_owned(),
            token: answer["token"].as_str().unwrap().to_owned(),
        }
    }

    /// Puts somebody into a space, however one gets in there.
    pub async fn join(&self, person: &Person, space_id: &str) {
        let (app, user_id, space_id) = (
            self.app.clone(),
            person.id.parse().unwrap(),
            space_id.parse().unwrap(),
        );
        let joined = self.app.store.write(move |write| {
            write
                .execute(
                    "INSERT INTO space_members (space_id, user_id, joined_at) VALUES (?1, ?2, 0)",
                    (space_id, user_id),
                )
                .map_err(StoreError::from)?;
            app.facts
                .set_member(write, space_id, user_id, Some(Vec::new()));
            Ok::<_, StoreError>(())
        });
        joined.await.unwrap();
    }

    pub async fn get(&self, path: &str) -> Answer {
        request(self.address, "GET", path, None, None).await
    }

    pub async fn post(&self, path: &str, body: &Value) -> Answer {
        request(self.address, "POST", path, None, Some(body)).await
    }
}

impl Person {
    pub async fn get(&self, path: &str) -> Answer {
        request(self.address, "GET", path, Some(&self.token), None).await
    }

    pub async fn post(&self, path: &str, body: &Value) -> Answer {
        request(self.address, "POST", path, Some(&self.token), Some(body)).await
    }

    pub async fn put(&self, path: &str, body: &Value) -> Answer {
        request(self.address, "PUT", path, Some(&self.token), Some(body)).await
    }

    pub async fn patch(&self, path: &str, body: &Value) -> Answer {
        request(self.address, "PATCH", path, Some(&self.token), Some(body)).await
    }

    pub async fn delete(&self, path: &str) -> Answer {
        request(self.address, "DELETE", path, Some(&self.token), None).await
    }

    pub async fn delete_with(&self, path: &str, body: &Value) -> Answer {
        request(self.address, "DELETE", path, Some(&self.token), Some(body)).await
    }

    /// Connects and waits for `ready`.
    pub async fn connect(&self) -> Socket {
        let mut socket = Socket::open(self.address).await;
        socket
            .send(&json!({ "type": "auth", "token": self.token, "resumable": true }))
            .await;
        socket.ready = socket.wait_for("ready").await;
        socket
    }
}

/// The clients read events with the types that the server writes them with. Whatever a
/// test makes the server say also shows that nothing is lost on the way.
fn assert_is_readable(text: &str, event: &Value) {
    let read: ServerEvent = serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("a client cannot read {event}: {error}"));
    assert_eq!(serde_json::to_value(read).unwrap(), *event);
}

/// A connected client.
pub struct Socket {
    stream: WebSocketStream<MaybeTlsStream<TcpStream>>,
    /// What it started from.
    pub ready: Value,
    /// How many events came after `ready`.
    pub seen: u64,
}

impl Socket {
    pub async fn open(address: SocketAddr) -> Self {
        let (stream, _) = connect_async(format!("ws://{address}/ws")).await.unwrap();
        Self {
            stream,
            ready: Value::Null,
            seen: 0,
        }
    }

    pub async fn send(&mut self, event: &Value) {
        self.stream
            .send(Message::text(event.to_string()))
            .await
            .unwrap();
    }

    /// The next event, `None` once the connection is closed.
    #[track_caller]
    pub fn next(&mut self) -> impl Future<Output = Option<Value>> + '_ {
        let caller = std::panic::Location::caller();
        async move {
            loop {
                let message = timeout(PATIENCE, self.stream.next())
                    .await
                    .unwrap_or_else(|_| panic!("nothing came, waited for at {caller}"));
                match message {
                    Some(Ok(Message::Text(text))) => {
                        let event: Value = serde_json::from_str(&text).unwrap();
                        assert_is_readable(&text, &event);
                        self.seen += u64::from(!matches!(
                            event["type"].as_str(),
                            Some("ready" | "resumed" | "pong")
                        ));
                        return Some(event);
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
                    Some(Ok(_)) => {}
                }
            }
        }
    }

    /// The next event of this type. Others in between are skipped.
    #[track_caller]
    pub fn wait_for<'a>(&'a mut self, kind: &'a str) -> impl Future<Output = Value> + 'a {
        let caller = std::panic::Location::caller();
        async move {
            loop {
                let event = self
                    .next()
                    .await
                    .unwrap_or_else(|| panic!("closed before {kind}, waited for at {caller}"));
                if event["type"] == kind {
                    return event;
                }
            }
        }
    }

    /// Everything that came until now: the server answers a ping after it.
    pub async fn drain(&mut self) -> Vec<Value> {
        self.send(&json!({ "type": "ping" })).await;
        let mut events = Vec::new();
        while let Some(event) = self.next().await {
            if event["type"] == "pong" {
                break;
            }
            events.push(event);
        }
        events
    }

    /// Breaks the connection without a word.
    pub fn cut(self) {
        drop(self.stream);
    }
}

/// One request over a connection of its own.
pub async fn request(
    address: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> Answer {
    let body = body.map_or_default(Value::to_string);
    let authorization = token.map_or_default(|token| format!("Authorization: Bearer {token}\r\n"));
    let kind = if body.is_empty() {
        ""
    } else {
        "Content-Type: application/json\r\n"
    };
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{authorization}{kind}Content-Length: {}\r\n\r\n",
        body.len()
    );
    exchange(address, &[head.as_bytes(), body.as_bytes()].concat()).await
}

/// Sends bytes as they are and reads the answer.
pub async fn exchange(address: SocketAddr, request: &[u8]) -> Answer {
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(request).await.unwrap();
    let mut answer = Vec::new();
    timeout(PATIENCE, stream.read_to_end(&mut answer))
        .await
        .unwrap()
        .unwrap();

    let answer = String::from_utf8_lossy(&answer).into_owned();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let text = if head.to_lowercase().contains("transfer-encoding: chunked") {
        unchunk(body)
    } else {
        body.to_owned()
    };
    Answer {
        status: head.split(' ').nth(1).unwrap().parse().unwrap(),
        headers: head.to_lowercase(),
        text,
    }
}

fn unchunk(mut body: &str) -> String {
    let mut text = String::new();
    while let Some((length, rest)) = body.split_once("\r\n") {
        let length = usize::from_str_radix(length, 16).unwrap();
        if length == 0 {
            break;
        }
        text.push_str(&rest[..length]);
        body = &rest[length + 2..];
    }
    text
}
