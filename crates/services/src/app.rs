use std::{
    path::PathBuf,
    sync::{Arc, Weak},
};

use tokio::{runtime::Handle, sync::Semaphore};
use veyvox_domain::{
    ids::{ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ChannelKind, ErrorCode, ServerEvent};
use veyvox_store::{Store, Write, rusqlite::Connection};

use crate::{
    Refusal, Result,
    accounts::{Passwords, SessionTokens},
    assets::Assets,
    bots::BotLimits,
    clock,
    facts::{Dm, Facts, Space},
    files::Files,
    games::{GameSettings, Games},
    hub::{Audience, Hub},
    id_generator::IdGenerator,
    instance::updates::{ReleaseSettings, Updates},
    limits::Limit,
    media::Media,
    outbound::{Outbound, Reach},
    play::Play,
    presence::Presence,
    push::{self, Push},
    storage::Storage,
    uploads::{Staging, Uploads},
    voice::{self, Voice},
    webhooks::WebhookLimits,
};

/// Where uploads are until they are whole, in the directory of all files: moving a
/// file within a disk is one step.
const UNFINISHED: &str = ".tus";
/// Where the pictures of stickers are, in the same directory.
const STICKERS: &str = "stickers";
/// Where the icons of games are.
const GAME_ICONS: &str = "game-icons";

/// Messages whose links are looked at at the same time.
const PREVIEWS_AT_ONCE: usize = 16;

/// What the operator decided, apart from what admins change while it runs.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Signs the sessions.
    pub jwt_secret: String,
    /// How long a session lasts, in seconds.
    pub session_seconds: i64,
    /// How hard passwords are to guess: the logarithm of the work.
    pub password_cost: u32,
    /// The directory of the database. Its disk is the one that must not be full.
    pub data: PathBuf,
    /// Where uploaded files are.
    pub uploads: PathBuf,
    /// The largest file somebody may upload, in bytes, until an admin decides.
    pub max_upload_size: u64,
    /// The largest sticker somebody may upload, in bytes, until an admin decides.
    pub max_sticker_size: u64,
    /// How long an upload may take to be whole, in milliseconds.
    pub upload_lifetime_ms: i64,
    /// The address people reach this instance at, without a slash at its end.
    pub public_origin: String,
    /// The host of `veyvox-play`, if it is not the one of this instance, and its port, if
    /// players reach it at another one.
    pub game_host: Option<String>,
    /// Whether browsers are notified while no client is open (Web Push).
    pub web_push: bool,
    /// Where to search for GIFs.
    pub gif_service: String,
    /// Whether links may lead to this machine. Only for tests.
    pub links_reach_this_machine: bool,
    /// Games people play in a call.
    pub games: GameSettings,
    /// Whether anybody can sign up, until an admin decides.
    pub registration_open: bool,
    /// What runs here, and how to find out about newer versions.
    pub release: ReleaseSettings,
}

/// Everything a feature works with. Cheap to clone; all clones are the same.
#[derive(Clone)]
pub struct App(Arc<Parts>);

/// The parts of an [`App`].
pub struct Parts {
    /// Runs what goes on after an answer. Changes are stored on a thread that is not
    /// one of its own, so [`tokio::spawn`] does not work after a commit.
    pub runtime: Handle,
    /// The database.
    pub store: Store,
    /// What is known without asking it.
    pub facts: Facts,
    /// Who is connected.
    pub hub: Hub,
    /// Who appears how.
    pub presence: Presence,
    /// Makes ids.
    pub ids: IdGenerator,
    /// What the operator decided.
    pub settings: Settings,
    /// Hashes passwords.
    pub(crate) passwords: Passwords,
    /// Signs and reads sessions.
    pub(crate) sessions: SessionTokens,
    /// Who is in which call.
    pub voice: Voice,
    /// Who plays what in real time.
    pub play: Play,
    /// Files people uploaded.
    pub files: Files,
    /// Whether there is a newer version.
    pub(crate) updates: Updates,
    /// Files that are not whole yet.
    pub(crate) uploads: Uploads,
    /// Games people play in a call.
    pub games: Games,
    /// Looks at pictures and videos.
    pub(crate) media: Media,
    /// Pictures of stickers.
    pub(crate) stickers: Assets,
    /// Stickers somebody uploads.
    pub(crate) sticker_uploads: Limit<UserId>,
    /// Icons of games.
    pub(crate) game_icons: Assets,
    /// Icons somebody uploads.
    pub(crate) icon_uploads: Limit<UserId>,
    /// Sounds somebody uploads.
    pub(crate) sound_uploads: Limit<UserId>,
    /// Sounds somebody plays.
    pub(crate) sound_plays: Limit<UserId>,
    /// Sounds that are played in a call.
    pub(crate) sounds_in_call: Limit<ConversationId>,
    /// Sounds somebody renames.
    pub(crate) sound_edits: Limit<UserId>,
    /// Cleans up.
    pub(crate) storage: Storage,
    /// Asks other servers.
    pub(crate) outbound: Outbound,
    /// Messages whose links are looked at.
    pub(crate) previews: Semaphore,
    /// Links somebody asks about.
    pub(crate) link_questions: Limit<UserId>,
    /// GIFs somebody searches for.
    pub(crate) gif_searches: Limit<UserId>,
    /// Messages somebody sends.
    pub(crate) messages: Limit<UserId>,
    /// Reactions somebody adds and takes away.
    pub reactions: Limit<UserId>,
    /// Messages somebody pins and unpins.
    pub pins: Limit<UserId>,
    /// Requests somebody makes to join spaces.
    pub(crate) join_requests: Limit<UserId>,
    /// People somebody pokes.
    pub(crate) pokes: Limit<UserId>,
    /// Tries at the password of an account that is signed in.
    pub(crate) password_checks: Limit<UserId>,
    /// Attempts to sign in, by address and name.
    pub(crate) sign_ins: Limit<(String, String)>,
    /// What people do with bots.
    pub(crate) bot_limits: BotLimits,
    /// How often webhooks can be used and changed.
    pub(crate) webhook_limits: WebhookLimits,
    /// Notifies people whose client is closed.
    pub(crate) push: Push,
}

impl From<Arc<Parts>> for App {
    fn from(parts: Arc<Parts>) -> Self {
        Self(parts)
    }
}

impl std::ops::Deref for App {
    type Target = Parts;

    fn deref(&self) -> &Parts {
        &self.0
    }
}

impl App {
    /// Starts from what is in the database.
    ///
    /// # Errors
    ///
    /// Fails if the database cannot be read, or cannot store the first settings of
    /// a new instance.
    pub async fn open(store: Store, settings: Settings) -> Result<Self> {
        let worker = rand::random_range(0..1024);
        let has_push = settings.web_push;
        store
            .write(move |write| {
                ensure_defaults(write, worker)?;
                if !has_push {
                    push::forget_everybody(write)?;
                }
                voice::mark_interrupted(write)
            })
            .await?;
        let (facts, worker, newest) = store
            .read(|connection| {
                let worker =
                    connection.query_row("SELECT worker_id FROM instance_settings", [], |row| {
                        row.get::<_, u16>(0)
                    })?;
                Ok::<_, crate::Failure>((Facts::load(connection)?, worker, newest_id(connection)?))
            })
            .await?;

        let (voice, records) = Voice::new();
        let (push, happened) = Push::new();

        let parts = Arc::new(Parts {
            runtime: Handle::current(),
            hub: Hub::new(facts.clone()),
            presence: Presence::default(),
            voice,
            play: Play::default(),
            ids: IdGenerator::new(worker, newest),
            passwords: Passwords::new(settings.password_cost),
            sessions: SessionTokens::new(&settings.jwt_secret, settings.session_seconds),
            files: Files::new(settings.uploads.clone()),
            updates: Updates::default(),
            uploads: Uploads::new(Staging::new(settings.uploads.join(UNFINISHED))),
            games: Games::new(settings.games.clone()),
            media: Media::new(),
            stickers: Assets::new(settings.uploads.join(STICKERS), "sticker_assets"),
            sticker_uploads: Limit::new(30, 0.5),
            game_icons: Assets::new(settings.uploads.join(GAME_ICONS), "game_icon_assets"),
            storage: Storage::default(),
            icon_uploads: Limit::new(10, 1.0 / 6.0),
            sound_uploads: Limit::new(10, 1.0 / 6.0),
            sound_edits: Limit::new(30, 0.5),
            sound_plays: Limit::new(1, 0.5),
            sounds_in_call: Limit::new(1, 0.5),
            outbound: Outbound::new(if settings.links_reach_this_machine {
                Reach::ThisMachineToo
            } else {
                Reach::Public
            }),
            previews: Semaphore::new(PREVIEWS_AT_ONCE),
            link_questions: Limit::new(30, 0.5),
            gif_searches: Limit::new(30, 0.5),
            messages: Limit::new(12, 2.0),
            reactions: Limit::new(20, 5.0),
            pins: Limit::new(10, 0.5),
            join_requests: Limit::new(5, 1.0 / 12.0),
            pokes: Limit::new(5, 5.0 / 60.0),
            password_checks: Limit::new(10, 1.0 / 12.0),
            sign_ins: Limit::new(10, 1.0 / 12.0),
            bot_limits: BotLimits::default(),
            webhook_limits: WebhookLimits::default(),
            push,
            store,
            facts,
            settings,
        });
        tokio::spawn(voice::keep_records(Arc::downgrade(&parts), records));
        tokio::spawn(push::look_at(Arc::downgrade(&parts), happened));
        Ok(Self(parts))
    }

    /// For what must not keep the server from ending.
    pub(crate) fn downgrade(&self) -> Weak<Parts> {
        Arc::downgrade(&self.0)
    }

    /// Tells people something once a change is stored, in the order of the changes.
    pub fn announce(&self, write: &mut Write<'_>, audience: Audience, event: ServerEvent) {
        let app = self.clone();
        write.after_commit(move || app.hub.publish(&audience, &event));
    }

    /// Ends every session of an account and whatever it was in.
    pub fn sign_out(&self, user_id: UserId) {
        self.end_voice(user_id);
        self.hub.sign_out(user_id);
    }

    /// The space, for somebody who is in it.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found` or `not_space_member`.
    pub fn space_for(&self, user_id: UserId, space_id: SpaceId) -> Result<Arc<Space>> {
        let space = self.facts.space(space_id).ok_or(ErrorCode::SpaceNotFound)?;

        if space.members.contains_key(&user_id) {
            Ok(space)
        } else {
            Err(ErrorCode::NotSpaceMember.into())
        }
    }

    /// The space, for somebody who may do all of `needed` there.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found` or `missing_permission`.
    pub fn space_with(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        needed: Permissions,
    ) -> Result<Arc<Space>> {
        let space = self.facts.space(space_id).ok_or(ErrorCode::SpaceNotFound)?;
        let own = space.permissions(user_id, self.facts.is_admin(user_id));

        if own.allows(needed) {
            Ok(space)
        } else {
            Err(Refusal::missing(needed).into())
        }
    }

    /// The space of a channel, for somebody who sees it and may do all of `needed` in it.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found` or `missing_permission`.
    pub fn channel_with(
        &self,
        user_id: UserId,
        id: ConversationId,
        needed: Permissions,
    ) -> Result<Arc<Space>> {
        let space = self.facts.space_of(id).ok_or(ErrorCode::ChannelNotFound)?;
        let own = space.permissions_in(id, user_id, self.facts.is_admin(user_id));

        if own.allows(needed | Permissions::VIEW_CHANNEL) {
            Ok(space)
        } else {
            Err(Refusal::missing(needed).into())
        }
    }
}

/// A conversation and what it is.
#[derive(Debug, Clone)]
pub enum Conversation {
    /// A channel of a space.
    Channel(Arc<Space>, ChannelKind),
    /// A direct conversation.
    Dm(Arc<Dm>),
}

impl Facts {
    /// Whatever has this id, if anything.
    #[must_use]
    pub fn conversation(&self, id: ConversationId) -> Option<Conversation> {
        if let Some(space) = self.space_of(id) {
            let kind = space.channels.get(&id)?.kind;
            return Some(Conversation::Channel(space, kind));
        }

        self.dm(id).map(Conversation::Dm)
    }
}

/// What a new database lacks.
fn ensure_defaults(connection: &Connection, worker: u16) -> Result<()> {
    let now = clock::now();
    connection.execute(
        "INSERT INTO instance_settings (id, worker_id, updated_at) VALUES (1, ?1, ?2) ON CONFLICT DO NOTHING",
        (worker, now),
    )?;
    connection.execute(
        "UPDATE instance_settings SET installed_at = \
         coalesce((SELECT min(created_at) FROM users WHERE is_deleted = 0), ?1) WHERE installed_at IS NULL",
        [now],
    )?;
    // Somebody has to be able to manage the instance: the first who signed up.
    connection.execute(
        "UPDATE users SET is_admin = 1 WHERE id = ( \
           SELECT id FROM users WHERE is_deleted = 0 AND is_bot = 0 ORDER BY created_at, id LIMIT 1) \
         AND NOT EXISTS (SELECT 1 FROM users WHERE is_admin = 1 AND is_deleted = 0 AND is_bot = 0)",
        [],
    )?;
    Ok(())
}

fn newest_id(connection: &Connection) -> Result<u64> {
    let newest: i64 = connection.query_row(
        "SELECT max(coalesce((SELECT max(id) FROM messages), 0), coalesce((SELECT max(id) FROM users), 0), \
                    coalesce((SELECT max(id) FROM conversations), 0), coalesce((SELECT max(id) FROM reactions), 0), \
                    coalesce((SELECT max(id) FROM attachments), 0), coalesce((SELECT max(id) FROM roles), 0), \
                    coalesce((SELECT max(id) FROM soundboard_sounds), 0))",
        [],
        |row| row.get(0),
    )?;
    Ok(newest.unsigned_abs())
}
