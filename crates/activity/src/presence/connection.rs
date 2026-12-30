//! Talking to one program.

use std::{io, time::Duration};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::{Instant, sleep_until, timeout},
};

use super::{
    frame::{Inbox, Kind, Message, written},
    shown::{Push, Pushes},
    told::Told,
};

const LONGEST_CLIENT: usize = 64;
/// How long a program can take to say who it is, and to read an answer.
const PATIENCE: Duration = Duration::from_secs(10);
/// How many messages are read in [`PERIOD`]. Games tell something every few seconds; one
/// that tells more is read more slowly.
const MOST_MESSAGES: u32 = 50;
const PERIOD: Duration = Duration::from_secs(1);

/// The program did what is not allowed, with the code Discord has for it.
struct Refused(u16, &'static str);

enum Next {
    Answer(Kind, Value),
    Nothing,
    End,
}

/// Talks to a program until it goes or does what is not allowed.
pub(super) async fn talk(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    number: u64,
    pushes: &Pushes,
) -> io::Result<()> {
    let mut connection = Connection {
        number,
        client: None,
        pushes,
    };
    let mut inbox = Inbox::default();
    let mut bytes = vec![0; 4096];
    let mut period = (Instant::now(), 0);

    loop {
        let read = stream.read(&mut bytes);
        // Whoever has said who it is can be silent for as long as it wants.
        let read = if connection.client.is_some() {
            read.await?
        } else {
            timeout(PATIENCE, read).await??
        };
        if read == 0 {
            return Ok(());
        }
        inbox.add(&bytes[..read]);

        loop {
            let message = inbox.next().map_err(|_| Refused(4000, "malformed payload"));
            let next = match message {
                Ok(None) => break,
                Ok(Some(message)) => connection.hear(message),
                Err(refused) => Err(refused),
            };
            match next {
                Ok(Next::Answer(kind, content)) => answer(&mut stream, kind, &content).await?,
                Ok(Next::Nothing) => {}
                Ok(Next::End) => return Ok(()),
                Err(Refused(code, message)) => {
                    let content = json!({"code": code, "message": message});
                    return answer(&mut stream, Kind::Close, &content).await;
                }
            }
            slow_down(&mut period).await;
        }
    }
}

async fn answer(
    stream: &mut (impl AsyncWrite + Unpin),
    kind: Kind,
    content: &Value,
) -> io::Result<()> {
    timeout(PATIENCE, stream.write_all(&written(kind, content))).await?
}

/// Waits for the next period if there were too many messages in this one.
async fn slow_down((start, count): &mut (Instant, u32)) {
    if start.elapsed() >= PERIOD {
        (*start, *count) = (Instant::now(), 0);
    }

    *count += 1;
    if *count >= MOST_MESSAGES {
        sleep_until(*start + PERIOD).await;
    }
}

struct Connection<'a> {
    number: u64,
    /// Who it says it is, once it has.
    client: Option<String>,
    pushes: &'a Pushes,
}

impl Connection<'_> {
    fn hear(&mut self, message: Message) -> Result<Next, Refused> {
        let Message { kind, content } = message;
        let is_hello = kind == Some(Kind::Hello) || (kind.is_none() && self.client.is_none());
        if is_hello {
            return self.greet(&content);
        }

        let client = self
            .client
            .as_ref()
            .ok_or(Refused(4001, "expected handshake"))?;
        Ok(match kind {
            None | Some(Kind::Command) => self.obey(client, &content),
            Some(Kind::Ping) => {
                let content = if content.is_null() {
                    json!({})
                } else {
                    content
                };
                Next::Answer(Kind::Pong, content)
            }
            Some(Kind::Close) => Next::End,
            Some(Kind::Hello | Kind::Pong) => Next::Nothing,
        })
    }

    fn greet(&mut self, content: &Value) -> Result<Next, Refused> {
        let client = content.get("client_id").and_then(Value::as_str);
        let is_id = |id: &&str| {
            (1..=LONGEST_CLIENT).contains(&id.len())
                && id.bytes().all(|digit| digit.is_ascii_digit())
        };
        let client = client
            .filter(is_id)
            .ok_or(Refused(4004, "invalid client id"))?;
        self.client = Some(client.to_owned());

        // Libraries wait for this and read the person from it, who is nobody at Discord.
        let settings = json!({
            "cdn_host": "cdn.discordapp.com",
            "api_endpoint": "//discord.com/api",
            "environment": "production"
        });
        let person = json!({
            "id": "123456789012345678",
            "username": "veyvox",
            "discriminator": "0",
            "avatar": null,
            "bot": false,
            "flags": 0
        });
        let content = json!({
            "cmd": "DISPATCH",
            "evt": "READY",
            "data": {"v": 1, "cfg": settings, "config": settings, "user": person}
        });
        Ok(Next::Answer(Kind::Command, content))
    }

    fn obey(&self, client: &str, content: &Value) -> Next {
        let command = content
            .get("cmd")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // By this the program knows what is answered.
        let nonce = content
            .get("nonce")
            .filter(|nonce| nonce.is_string() || nonce.is_number());
        let arguments = content.get("args").unwrap_or(&Value::Null);

        let (data, event) = match command {
            "SET_ACTIVITY" => (self.set_activity(client, arguments), None),
            // Nothing they can be told about ever happens here.
            "SUBSCRIBE" | "UNSUBSCRIBE" => {
                let event = arguments.get("evt").and_then(Value::as_str);
                (json!({"evt": event}), None)
            }
            "DISPATCH" => return Next::Nothing,
            _ => (
                json!({"code": -1, "message": "unsupported command"}),
                Some("ERROR"),
            ),
        };

        let command = if command.is_empty() {
            "UNKNOWN"
        } else {
            command
        };
        let content = json!({"cmd": command, "data": data, "evt": event, "nonce": nonce});
        Next::Answer(Kind::Command, content)
    }

    fn set_activity(&self, client: &str, arguments: &Value) -> Value {
        let told = arguments
            .get("activity")
            .and_then(Value::as_object)
            .map(Told::read);
        let data = json!(told);
        let process = arguments.get("pid").and_then(Value::as_u64);
        self.pushes.set(
            self.number,
            told.map(|told| Push {
                client: client.to_owned(),
                process: process
                    .and_then(|id| u32::try_from(id).ok())
                    .filter(|id| *id > 0),
                told,
            }),
        );

        data
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tokio::{io::DuplexStream, sync::watch, task::JoinHandle};

    use super::*;

    struct Game {
        stream: DuplexStream,
        inbox: Inbox,
        shown: watch::Receiver<Option<Push>>,
        server: JoinHandle<io::Result<()>>,
    }

    impl Game {
        fn connect() -> Self {
            let (stream, other) = tokio::io::duplex(64 * 1024);
            let (sender, shown) = watch::channel(None);
            let server = async move { talk(other, 0, &Pushes::new(sender)).await };

            Self {
                stream,
                inbox: Inbox::default(),
                shown,
                server: tokio::spawn(server),
            }
        }

        async fn greeted() -> Self {
            let mut game = Self::connect();
            let ready = game
                .ask(Kind::Hello, &json!({"v": 1, "client_id": "42"}))
                .await;
            assert_eq!(ready.content["evt"], "READY");
            game
        }

        async fn send(&mut self, bytes: &[u8]) {
            self.stream.write_all(bytes).await.expect("sent");
        }

        async fn answer(&mut self) -> Message {
            loop {
                if let Some(message) = self.inbox.next().expect("a message") {
                    return message;
                }
                let mut bytes = [0; 4096];
                let read = self.stream.read(&mut bytes).await.expect("an answer");
                assert!(read > 0, "it was closed");
                self.inbox.add(&bytes[..read]);
            }
        }

        async fn ask(&mut self, kind: Kind, content: &Value) -> Message {
            self.send(&written(kind, content)).await;
            self.answer().await
        }

        fn shows(&self) -> Option<String> {
            self.shown
                .borrow()
                .as_ref()
                .and_then(|push| push.told.name.clone())
        }
    }

    fn activity(name: &str) -> Value {
        json!({"cmd": "SET_ACTIVITY", "args": {"pid": 7, "activity": {"name": name}}, "nonce": "n"})
    }

    #[rstest]
    #[case::framed(true)]
    #[case::bare(false)]
    #[tokio::test]
    async fn a_program_is_greeted_and_shown(#[case] is_framed: bool) {
        let mut game = Game::connect();
        let bytes = |kind, content: &Value| {
            if is_framed {
                written(kind, content)
            } else {
                content.to_string().into_bytes()
            }
        };

        // Both at once, as some libraries send them.
        let hello = bytes(Kind::Hello, &json!({"v": 1, "client_id": "42"}));
        let both = [hello, bytes(Kind::Command, &activity("Game"))].concat();
        game.send(&both).await;

        let ready = game.answer().await;
        assert_eq!(
            (ready.kind, &ready.content["evt"]),
            (Some(Kind::Command), &json!("READY"))
        );
        assert_eq!(ready.content["data"]["config"]["environment"], "production");
        let answer = json!({
            "cmd": "SET_ACTIVITY",
            "data": {"type": "playing", "name": "Game"},
            "evt": null,
            "nonce": "n"
        });
        assert_eq!(game.answer().await.content, answer);
        let shown = game.shown.borrow().clone().expect("something");
        assert_eq!((shown.client.as_str(), shown.process), ("42", Some(7)));
    }

    #[tokio::test]
    async fn a_program_can_take_back_what_it_told() {
        let mut game = Game::greeted().await;
        game.ask(Kind::Command, &activity("Game")).await;
        assert_eq!(game.shows().as_deref(), Some("Game"));

        let nothing =
            json!({"cmd": "SET_ACTIVITY", "args": {"pid": 7, "activity": null}, "nonce": 5});
        let answer = game.ask(Kind::Command, &nothing).await.content;

        let expected = json!({"cmd": "SET_ACTIVITY", "data": null, "evt": null, "nonce": 5});
        assert_eq!(answer, expected);
        assert_eq!(game.shows(), None);
    }

    #[rstest]
    #[case::subscribe(
        json!({"cmd": "SUBSCRIBE", "args": {"evt": "ACTIVITY_JOIN"}, "nonce": "1"}),
        json!({"cmd": "SUBSCRIBE", "data": {"evt": "ACTIVITY_JOIN"}, "evt": null, "nonce": "1"})
    )]
    #[case::unknown(
        json!({"cmd": "AUTHORIZE", "nonce": []}),
        json!({"cmd": "AUTHORIZE", "data": {"code": -1, "message": "unsupported command"}, "evt": "ERROR", "nonce": null})
    )]
    #[case::no_command(
        json!(null),
        json!({"cmd": "UNKNOWN", "data": {"code": -1, "message": "unsupported command"}, "evt": "ERROR", "nonce": null})
    )]
    #[tokio::test]
    async fn commands_are_answered(#[case] command: Value, #[case] expected: Value) {
        let mut game = Game::greeted().await;

        assert_eq!(game.ask(Kind::Command, &command).await.content, expected);
    }

    #[rstest]
    #[case(json!({"a": 1}), json!({"a": 1}))]
    #[case(json!(null), json!({}))]
    #[tokio::test]
    async fn a_ping_comes_back(#[case] content: Value, #[case] expected: Value) {
        let answer = Game::greeted().await.ask(Kind::Ping, &content).await;

        assert_eq!((answer.kind, answer.content), (Some(Kind::Pong), expected));
    }

    #[rstest]
    #[case::no_number(written(Kind::Hello, &json!({"client_id": "abc"})), 4004)]
    #[case::not_a_text(written(Kind::Hello, &json!({"client_id": 42})), 4004)]
    #[case::long_id(written(Kind::Hello, &json!({"client_id": "1".repeat(65)})), 4004)]
    #[case::nothing(written(Kind::Hello, &json!(null)), 4004)]
    #[case::command_first(written(Kind::Command, &activity("Game")), 4001)]
    #[case::other_protocol(b"GET / HTTP/1.1\r\n\r\n".to_vec(), 4000)]
    #[tokio::test]
    async fn a_program_that_does_not_say_who_it_is_is_sent_away(
        #[case] bytes: Vec<u8>,
        #[case] code: u16,
    ) {
        let mut game = Game::connect();
        game.send(&bytes).await;

        let answer = game.answer().await;
        assert_eq!(
            (answer.kind, &answer.content["code"]),
            (Some(Kind::Close), &json!(code))
        );
        assert!(game.server.await.expect("no panic").is_ok());
        assert!(game.shown.borrow().is_none());
    }

    #[tokio::test]
    async fn a_program_can_say_goodbye() {
        let mut game = Game::greeted().await;
        game.send(&written(Kind::Close, &json!({}))).await;

        assert!(game.server.await.expect("no panic").is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_program_that_says_nothing_is_not_waited_for() {
        let game = Game::connect();

        let start = Instant::now();
        assert!(game.server.await.expect("no panic").is_err());
        assert_eq!(start.elapsed().as_secs(), PATIENCE.as_secs());
    }

    #[tokio::test(start_paused = true)]
    async fn a_program_that_tells_too_much_is_read_slowly() {
        let mut game = Game::greeted().await;

        let start = Instant::now();
        for _ in 0..500 {
            game.ask(Kind::Command, &activity("Game")).await;
        }
        assert!(start.elapsed() >= 9 * PERIOD);
    }
}
