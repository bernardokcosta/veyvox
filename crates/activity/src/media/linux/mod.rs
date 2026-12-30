//! What plays on Linux, from players that can be controlled over D-Bus (MPRIS).
//!
//! Players tell when something changes. All are then read again, which is a message to and
//! from each.

use std::{collections::HashMap, num::NonZeroUsize, time::Duration};

use futures_util::{FutureExt, StreamExt, stream};
use tokio::{
    runtime::Handle,
    sync::watch,
    task::AbortHandle,
    time::{sleep, timeout},
};
use zbus::{
    Array, Connection, MatchRule, MessageStream, OwnedVariant, Variant,
    fdo::{DBusProxy, PropertiesProxy},
    message::Type,
    names::{InterfaceName, OwnedBusName},
};

use super::{News, Track, address};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// Changes come in groups: a new song has a new title, then a new length.
const TOGETHER: Duration = Duration::from_millis(100);
/// How long to wait before trying again without a bus.
const AGAIN: Duration = Duration::from_secs(30);
/// A player that does not answer must not keep the others from being read.
const PATIENCE: Duration = Duration::from_secs(3);
/// The most changes that wait to be looked at.
const QUEUE: NonZeroUsize = NonZeroUsize::new(64).unwrap();

/// Listens to players until it is dropped.
pub(crate) struct Listening(AbortHandle);

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Tells what plays. The player of `NetEase` tells it like others do here, so its processes
/// do not matter.
pub(crate) fn listen(
    runtime: &Handle,
    _netease: watch::Receiver<Vec<u32>>,
    tell: impl Fn(News) + Send + Sync + 'static,
) -> Listening {
    let task = runtime.spawn(async move {
        loop {
            let followed = async { follow(&Connection::session().await?, &tell).await };
            if let Err(error) = followed.await {
                tracing::debug!(%error, "players are not listened to");
            }
            tell(News::Silence);
            sleep(AGAIN).await;
        }
    });

    Listening(task.abort_handle())
}

/// Tells what plays until the bus is gone.
async fn follow(bus: &Connection, tell: &(impl Fn(News) + Send + Sync)) -> zbus::Result<()> {
    // Before the first look, so that nothing is missed in between.
    let mut changes = stream::select_all([
        changes(
            bus,
            Some(PATH),
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        )
        .await?,
        changes(bus, Some(PATH), PLAYER, "Seeked").await?,
        changes(bus, None, "org.freedesktop.DBus", "NameOwnerChanged").await?,
    ]);
    let names = DBusProxy::new(bus).await?;

    loop {
        tell(
            first_playing(bus, &names)
                .await?
                .map_or(News::Silence, News::Plays),
        );

        let next = changes.next().await;
        next.ok_or(zbus::Error::InterfaceNotFound)??;
        sleep(TOGETHER).await;
        while let Some(Some(_)) = changes.next().now_or_never() {}
    }
}

async fn changes(
    bus: &Connection,
    path: Option<&'static str>,
    interface: &'static str,
    signal: &'static str,
) -> zbus::Result<MessageStream> {
    let mut rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(interface)
        .member(signal);
    rule = match path {
        Some(path) => rule.path(path),
        None => rule.arg0ns("org.mpris.MediaPlayer2"),
    };

    MessageStream::for_match_rule(rule.build()?, bus, Some(QUEUE)).await
}

/// What the first player plays that plays something.
async fn first_playing(bus: &Connection, names: &DBusProxy<'_>) -> zbus::Result<Option<Track>> {
    let mut players = names.list_names().await?;
    players.retain(|name| name.starts_with(PREFIX));

    for player in players {
        let track = timeout(PATIENCE, read(bus, &player)).await;
        if let Ok(Ok(Some(track))) = track {
            return Ok(Some(track));
        }
    }

    Ok(None)
}

async fn read(bus: &Connection, player: &OwnedBusName) -> zbus::Result<Option<Track>> {
    let about = PropertiesProxy::builder(bus)
        .destination(player)
        .path(PATH)
        .build()
        .await?;
    let interface = InterfaceName::try_from(PLAYER)?;
    let status = about.get(interface.clone(), "PlaybackStatus").await?;
    if text(&status) != Some("Playing") {
        return Ok(None);
    }

    let metadata = about.get(interface.clone(), "Metadata").await?;
    let metadata = HashMap::<String, OwnedVariant>::try_from(metadata)?;
    // Some cannot tell it.
    let position = about.get(interface, "Position").await.ok();

    let name = player.strip_prefix(PREFIX).unwrap_or_default();
    Ok(track(name, &metadata, position.as_deref()))
}

fn track(
    player: &str,
    metadata: &HashMap<String, OwnedVariant>,
    position: Option<&Variant<'_>>,
) -> Option<Track> {
    let text = |name| {
        metadata
            .get(name)
            .and_then(|value| text(value))
            .unwrap_or_default()
            .trim()
    };
    let title = text("xesam:title");
    let cover = text("mpris:artUrl");

    (!title.is_empty()).then(|| Track {
        title: title.to_owned(),
        artist: metadata
            .get("xesam:artist")
            .map_or_default(|artists| all(artists)),
        album: text("xesam:album").to_owned(),
        // Most are files of this computer, which nobody else can see.
        cover: cover.starts_with("https://").then(|| cover.to_owned()),
        length: metadata
            .get("mpris:length")
            .and_then(|value| milliseconds(value)),
        position: position.and_then(milliseconds),
        player: name_of(player),
        address: address::of_track(text("xesam:url")),
        is_video: false,
    })
}

fn text<'a>(value: &'a Variant<'_>) -> Option<&'a str> {
    match value {
        Variant::Str(text) => Some(text.as_str()),
        Variant::Variant(inner) => text(inner),
        _ => None,
    }
}

/// A list of names as one text. Some give one name instead of a list.
fn all(names: &Variant<'_>) -> String {
    let texts = |names: &Array<'_>| names.iter().filter_map(text).collect::<Vec<_>>().join(", ");
    let names = match names {
        Variant::Array(names) => texts(names),
        name => text(name).unwrap_or_default().to_owned(),
    };

    names.trim().to_owned()
}

/// Times are in microseconds, in numbers of any kind.
fn milliseconds(value: &Variant<'_>) -> Option<i64> {
    let time = match value {
        Variant::I64(time) => *time,
        Variant::U64(time) => i64::try_from(*time).ok()?,
        Variant::I32(time) => i64::from(*time),
        Variant::U32(time) => i64::from(*time),
        #[expect(
            clippy::cast_possible_truncation,
            reason = "less than a microsecond is lost"
        )]
        Variant::F64(time) => *time as i64,
        _ => return None,
    };

    Some(time / 1000).filter(|time| *time >= 0)
}

/// What people call the player with this name on the bus. Another instance of a player has
/// more after its name.
fn name_of(player: &str) -> String {
    let player = player.split('.').next().unwrap_or_default();
    let known = match player.to_lowercase().as_str() {
        "spotify" => "Spotify",
        "netease-cloud-music" => "网易云音乐",
        "qqmusic" => "QQ音乐",
        "vlc" => "VLC",
        _ => {
            let mut letters = player.chars();
            let first = letters.next().map(|first| first.to_uppercase().to_string());
            return first.unwrap_or_default() + letters.as_str();
        }
    };

    known.to_owned()
}

#[cfg(test)]
mod tests;
