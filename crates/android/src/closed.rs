//! What somebody presses on a notification while nobody sees the app, or it is closed. Android
//! may have stopped its connection then, so this signs in by itself, does it and leaves.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::time::{sleep, timeout};
use veyvox_client::{
    Token,
    api::Api,
    session::Session,
    world::{
        World,
        outbox::{Outgoing, Sending},
    },
};
use veyvox_domain::ids::ConversationId;
use veyvox_java::{Question, bridge};
use veyvox_protocol::ClientEvent;
use veyvox_ui::Press;

use crate::secrets::SERVER;

/// Android lets the app do something for ten seconds.
const PATIENCE: Duration = Duration::from_secs(9);
/// Until what was said is with the server.
const LAST_WORDS: Duration = Duration::from_millis(500);

/// Does it, and says whether that worked.
pub(crate) fn act(press: &Press) -> bool {
    let secret = |name: &str| bridge::ask::<Option<String>>(&Question::Secret { name }).flatten();
    let Some(server) = secret(SERVER) else {
        return false;
    };
    let (Some(token), Ok(origin)) = (secret(&server), server.parse()) else {
        return false;
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let (Ok(runtime), Ok(http)) = (runtime, veyvox_client::link::http_client()) else {
        return false;
    };
    runtime.block_on(async {
        let api = Api::new(http.clone(), origin);
        let session = Session::start(http, &api, Token::new(token));
        timeout(PATIENCE, carry(session, press))
            .await
            .unwrap_or(false)
    })
}

async fn carry(mut session: Session, press: &Press) -> bool {
    let mut world = None;
    let mut is_asked = false;
    while let Some(update) = session.next().await {
        let needs = update.apply(&mut world, now_ms());
        session.ask(needs);
        let Some(world) = &mut world else {
            continue;
        };
        match press {
            Press::Reply(id, text) if !is_asked => {
                if let Some(kind) = world.kind(*id) {
                    is_asked = true;
                    let message = Outgoing::new((kind, *id), text.clone(), None, now_ms());
                    session.ask(world.send(message));
                }
            }
            Press::Reply(id, _) => {
                if let Some(went) = went(world, *id) {
                    return went;
                }
            }
            Press::Read(id, message) => {
                let read = world.read_until(*id, *message);
                return say(&session, read).await;
            }
            Press::Decline(id) => {
                let no = ClientEvent::DmCallReject { dm_channel_id: *id };
                return say(&session, Some(no)).await;
            }
            // There is no call without the app, and to accept one opens it.
            Press::Accept(_) | Press::Mute(_) | Press::Leave => return false,
        }
    }
    false
}

/// Whether the message is with the server, or cannot get there. `None` while it is on its way.
fn went(world: &World, id: ConversationId) -> Option<bool> {
    match world.outgoing(id).next().map(|message| &message.state) {
        None => Some(true),
        Some(Sending::Failed(_)) => Some(false),
        Some(_) => None,
    }
}

async fn say(session: &Session, event: Option<ClientEvent>) -> bool {
    let is_said = event.is_none_or(|event| session.speaker().say(event));
    sleep(LAST_WORDS).await;
    is_said
}

fn now_ms() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| i64::try_from(now.as_millis()).unwrap_or(i64::MAX))
}
