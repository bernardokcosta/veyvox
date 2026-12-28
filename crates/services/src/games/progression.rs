//! What stays of a game: the results of its rounds, and who has played how well.
//!
//! How many points a round gives is up to each game. Here is only what is true for all
//! of them, and that a round counts once however often a game reports it.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize, de::IgnoredAny};
use serde_json::Value;
use veyvox_domain::ids::{ConversationId, SpaceId, UserId};
use veyvox_protocol::{ErrorCode, User};
use veyvox_store::{
    StoreError, Write,
    rusqlite::{self, Connection, OptionalExtension, Row, named_params, params},
};

use crate::{
    App, Result,
    accounts::{PROFILE_COLUMNS, PROFILE_WIDTH, ProfileRow},
    clock,
    presence::Presence,
};

/// Numbers that JavaScript has exactly.
const MAX_NUMBER: i64 = (1 << 53) - 1;
/// Everybody with a finished round who is still in the space. Two with as many points
/// share a place.
const RANKED: &str = "ranked AS ( \
    SELECT stats.user_id, stats.total_xp, stats.wins, stats.completed_rounds, \
      rank() OVER (ORDER BY stats.total_xp DESC) AS place \
    FROM game_player_stats AS stats \
      JOIN users ON users.id = stats.user_id AND users.is_deleted = 0 AND users.is_bot = 0 \
      JOIN space_members USING (space_id, user_id) \
    WHERE stats.game_id = :game AND stats.space_id = :space AND stats.completed_rounds > 0)";

/// How a round ended for somebody.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Completed,
    Abandoned,
    Unranked,
}

impl Outcome {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Abandoned => "abandoned",
            Self::Unranked => "unranked",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [Self::Completed, Self::Abandoned, Self::Unranked]
            .into_iter()
            .find(|outcome| outcome.as_str() == text)
    }
}

/// How somebody did in a round.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Participant {
    user_id: UserId,
    place: Option<i64>,
    #[serde(default)]
    team: Option<i64>,
    score: Option<i64>,
    xp: i64,
    outcome: Outcome,
}

/// A round that ended, as a game reports it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Round {
    #[serde(rename = "roundId")]
    id: String,
    space_id: SpaceId,
    #[serde(default)]
    channel_id: Option<String>,
    #[serde(default = "first_version")]
    scoring_version: i64,
    #[serde(default)]
    finished_at: Option<Time>,
    participants: Vec<Participant>,
}

const fn first_version() -> i64 {
    1
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum Time {
    Milliseconds(i64),
    Text(String),
    Other(IgnoredAny),
}

/// A round that was stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SettledRound {
    round_id: String,
    status: &'static str,
    participants: Vec<Participant>,
}

/// Why a game does not get what it asks for. The text is for its author.
#[derive(Debug, thiserror::Error)]
pub(super) enum Refused {
    #[error("{0}")]
    Invalid(String),
    #[error("the database did not answer")]
    Store(#[from] StoreError),
}

impl From<rusqlite::Error> for Refused {
    fn from(error: rusqlite::Error) -> Self {
        Self::Store(error.into())
    }
}

fn invalid<T>(what: impl Into<String>) -> Result<T, Refused> {
    Err(Refused::Invalid(what.into()))
}

impl Round {
    fn check(&self) -> Result<(), Refused> {
        if self.id.trim().is_empty() {
            return invalid("Invalid roundId");
        }
        if !(1..=MAX_NUMBER).contains(&self.scoring_version) {
            return invalid("Invalid scoringVersion");
        }
        if self.participants.is_empty() {
            return invalid("Participants must be a non-empty array");
        }

        let mut seen = HashSet::new();
        for one in &self.participants {
            if !seen.insert(one.user_id) {
                return invalid(format!("Duplicate participant userId: {}", one.user_id));
            }
            one.check()?;
        }
        Ok(())
    }
}

impl Participant {
    fn check(&self) -> Result<(), Refused> {
        let is_exact = |number: &i64| (-MAX_NUMBER..=MAX_NUMBER).contains(number);

        if !(0..=MAX_NUMBER).contains(&self.xp) {
            return invalid("Invalid participant xp");
        }
        if self
            .place
            .is_some_and(|place| !(1..=MAX_NUMBER).contains(&place))
        {
            return invalid("Invalid participant place");
        }
        if !self.score.iter().chain(&self.team).all(is_exact) {
            return invalid("Invalid participant score or team");
        }
        if self.outcome != Outcome::Completed && (self.xp != 0 || self.place.is_some()) {
            return invalid("Abandoned or unranked participants must have xp 0 and place null");
        }
        Ok(())
    }
}

/// Stores a round and gives everybody their points. One that is stored already is
/// returned as it was then.
pub(super) fn settle(
    write: &Write<'_>,
    game_id: &str,
    round: &Round,
) -> Result<SettledRound, Refused> {
    round.check()?;
    let stored = write
        .prepare_cached(
            "SELECT space_id FROM game_round_results WHERE game_id = ?1 AND round_id = ?2",
        )?
        .query_row((game_id, &round.id), |row| row.get::<_, SpaceId>(0))
        .optional()?;
    if let Some(space_id) = stored {
        if space_id != round.space_id {
            return invalid("Game round belongs to another space");
        }
        return load_round(write, game_id, &round.id);
    }

    let channel_id = channel_of(write, round)?;
    for one in &round.participants {
        check_member(write, round.space_id, one.user_id)?;
    }
    write.execute(
        "INSERT INTO game_round_results (game_id, round_id, space_id, channel_id, finished_at, scoring_version) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            game_id,
            round.id,
            round.space_id,
            channel_id,
            finished_at(write, round.finished_at.as_ref())?,
            round.scoring_version,
        ],
    )?;
    for one in &round.participants {
        insert_result(write, game_id, round, one)?;
    }
    load_round(write, game_id, &round.id)
}

/// The channel, if it still exists.
fn channel_of(connection: &Connection, round: &Round) -> Result<Option<ConversationId>, Refused> {
    let Some(id) = round
        .channel_id
        .as_ref()
        .and_then(|id| id.parse::<ConversationId>().ok())
    else {
        return Ok(None);
    };
    let space_id = connection
        .prepare_cached("SELECT space_id FROM channels WHERE id = ?1")?
        .query_row([id], |row| row.get::<_, SpaceId>(0))
        .optional()?;
    match space_id {
        None => Ok(None),
        Some(space_id) if space_id == round.space_id => Ok(Some(id)),
        Some(_) => invalid("Channel belongs to another space"),
    }
}

fn check_member(
    connection: &Connection,
    space_id: SpaceId,
    user_id: UserId,
) -> Result<(), Refused> {
    let is_member = connection
        .prepare_cached(
            "SELECT 1 FROM space_members JOIN users ON users.id = space_members.user_id \
             WHERE space_id = ?1 AND user_id = ?2 AND is_deleted = 0 AND is_bot = 0",
        )?
        .exists((space_id, user_id))?;
    if is_member {
        Ok(())
    } else {
        invalid(format!(
            "Participant is not an eligible human space member: {user_id}"
        ))
    }
}

fn finished_at(connection: &Connection, time: Option<&Time>) -> Result<i64, Refused> {
    let time = match time {
        None => return Ok(clock::now()),
        Some(Time::Milliseconds(time)) => Some(*time),
        // SQLite would take a bare number for a day of the Julian calendar.
        Some(Time::Text(text)) if text.as_bytes().get(4) == Some(&b'-') => connection
            .prepare_cached("SELECT CAST(round(unixepoch(?1, 'subsec') * 1000) AS INTEGER)")?
            .query_row([text], |row| row.get(0))?,
        Some(Time::Text(_) | Time::Other(_)) => None,
    };
    time.filter(|time| (0..=MAX_NUMBER).contains(time))
        .map_or_else(|| invalid("Invalid finishedAt timestamp"), Ok)
}

fn insert_result(
    write: &Write<'_>,
    game_id: &str,
    round: &Round,
    one: &Participant,
) -> Result<(), Refused> {
    write.execute(
        "INSERT INTO game_round_participants (game_id, round_id, user_id, place, team, score, xp, outcome) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            game_id,
            round.id,
            one.user_id,
            one.place,
            one.team,
            one.score,
            one.xp,
            one.outcome.as_str(),
        ],
    )?;
    if one.outcome != Outcome::Completed {
        return Ok(());
    }

    write.execute(
        "INSERT INTO game_player_stats (game_id, space_id, user_id, total_xp, wins, completed_rounds) \
         VALUES (?1, ?2, ?3, ?4, ?5, 1) \
         ON CONFLICT (game_id, space_id, user_id) DO UPDATE SET total_xp = total_xp + excluded.total_xp, \
           wins = wins + excluded.wins, completed_rounds = completed_rounds + 1",
        params![game_id, round.space_id, one.user_id, one.xp, one.place == Some(1)],
    )?;
    Ok(())
}

fn load_round(
    connection: &Connection,
    game_id: &str,
    round_id: &str,
) -> Result<SettledRound, Refused> {
    let participants = connection
        .prepare_cached(
            "SELECT user_id, place, team, score, xp, outcome FROM game_round_participants AS one \
               JOIN users ON users.id = one.user_id AND users.is_deleted = 0 \
             WHERE game_id = ?1 AND round_id = ?2 ORDER BY place IS NULL, place, user_id",
        )?
        .query_map((game_id, round_id), |row| {
            Ok(Participant {
                user_id: row.get(0)?,
                place: row.get(1)?,
                team: row.get(2)?,
                score: row.get(3)?,
                xp: row.get(4)?,
                outcome: Outcome::parse(&row.get::<_, String>(5)?).unwrap_or(Outcome::Unranked),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(SettledRound {
        round_id: round_id.to_owned(),
        status: "credited",
        participants,
    })
}

/// Which part of a ranking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Page {
    /// How many places, from 1 to 50.
    pub limit: i64,
    /// How many places to leave out.
    pub offset: i64,
}

impl Page {
    const MAX_LIMIT: i64 = 50;
    const MAX_OFFSET: i64 = 1_000_000;

    fn check(self) -> Result<Self, Refused> {
        let is_known = (1..=Self::MAX_LIMIT).contains(&self.limit)
            && (0..=Self::MAX_OFFSET).contains(&self.offset);
        if is_known {
            Ok(self)
        } else {
            invalid("Invalid ranking limit or offset")
        }
    }
}

/// Who has played a game how well in a space.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Ranking<Account = User> {
    pub game_id: String,
    pub space_id: SpaceId,
    pub limit: i64,
    pub offset: i64,
    /// How many people have a place.
    pub total: i64,
    pub entries: Vec<Rank<Account>>,
    /// Whoever asks, also if they are on another page or have no place.
    pub me: Rank<Account>,
}

/// Somebody's place.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Rank<Account = User> {
    pub user: Account,
    pub nickname: Option<String>,
    pub rank: Option<i64>,
    pub total_xp: i64,
    pub wins: i64,
    pub completed_rounds: i64,
}

impl<Account> Rank<Account> {
    fn map<Other>(self, change: impl FnOnce(Account) -> Other) -> Rank<Other> {
        Rank {
            user: change(self.user),
            nickname: self.nickname,
            rank: self.rank,
            total_xp: self.total_xp,
            wins: self.wins,
            completed_rounds: self.completed_rounds,
        }
    }
}

impl<Account> Ranking<Account> {
    fn map<Other>(self, change: impl Fn(Account) -> Other) -> Ranking<Other> {
        Ranking {
            game_id: self.game_id,
            space_id: self.space_id,
            limit: self.limit,
            offset: self.offset,
            total: self.total,
            entries: self
                .entries
                .into_iter()
                .map(|rank| rank.map(&change))
                .collect(),
            me: self.me.map(&change),
        }
    }
}

fn read_rank(row: &Row<'_>) -> rusqlite::Result<Rank<ProfileRow>> {
    Ok(Rank {
        user: ProfileRow::read(row, 0)?,
        nickname: row.get(PROFILE_WIDTH)?,
        rank: row.get(PROFILE_WIDTH + 1)?,
        total_xp: row.get(PROFILE_WIDTH + 2)?,
        wins: row.get(PROFILE_WIDTH + 3)?,
        completed_rounds: row.get(PROFILE_WIDTH + 4)?,
    })
}

fn load_ranking(
    connection: &Connection,
    game_id: &str,
    space_id: SpaceId,
    viewer: UserId,
    page: Page,
) -> Result<Ranking<ProfileRow>, Refused> {
    let page = page.check()?;
    let me = connection
        .prepare_cached(&format!(
            "WITH {RANKED} SELECT {PROFILE_COLUMNS}, member.nickname, place, coalesce(total_xp, 0), \
               coalesce(wins, 0), coalesce(completed_rounds, 0) \
             FROM users JOIN space_members AS member ON member.user_id = users.id AND member.space_id = :space \
               LEFT JOIN ranked ON ranked.user_id = users.id \
             WHERE users.id = :viewer AND is_deleted = 0 AND is_bot = 0"
        ))?
        .query_row(
            named_params! { ":game": game_id, ":space": space_id, ":viewer": viewer },
            read_rank,
        )
        .optional()?;
    let Some(me) = me else {
        return invalid("Game ranking viewer is not a current human member");
    };

    let total = connection
        .prepare_cached(&format!("WITH {RANKED} SELECT count(*) FROM ranked"))?
        .query_row(
            named_params! { ":game": game_id, ":space": space_id },
            |row| row.get(0),
        )?;
    let entries = connection
        .prepare_cached(&format!(
            "WITH {RANKED} SELECT {PROFILE_COLUMNS}, member.nickname, place, total_xp, wins, completed_rounds \
             FROM ranked JOIN users ON users.id = ranked.user_id \
               JOIN space_members AS member ON member.user_id = users.id AND member.space_id = :space \
             ORDER BY total_xp DESC, wins DESC, ranked.user_id LIMIT :limit OFFSET :offset"
        ))?
        .query_map(
            named_params! {
                ":game": game_id, ":space": space_id, ":limit": page.limit, ":offset": page.offset,
            },
            read_rank,
        )?
        .collect::<rusqlite::Result<_>>()?;

    Ok(Ranking {
        game_id: game_id.to_owned(),
        space_id,
        limit: page.limit,
        offset: page.offset,
        total,
        entries,
        me,
    })
}

/// The part of an account a game may rely on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Player {
    id: UserId,
    username: String,
    display_name: Option<String>,
    avatar: Option<String>,
    avatar_color: Option<String>,
}

impl Player {
    fn new(row: ProfileRow) -> Self {
        // Whether somebody is there is no business of a game.
        let user = row.view(&Presence::default());
        Self {
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            avatar: user.avatar,
            avatar_color: user.avatar_color,
        }
    }
}

/// The ranking as a game gets it.
pub(super) fn ranking_for_game(
    connection: &Connection,
    game_id: &str,
    space_id: SpaceId,
    viewer: UserId,
    page: Page,
) -> Result<Ranking<Player>, Refused> {
    Ok(load_ranking(connection, game_id, space_id, viewer, page)?.map(Player::new))
}

/// How somebody appears in a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Profile {
    user_id: UserId,
    username: String,
    display_name: String,
    nickname: Option<String>,
    avatar_url: Option<String>,
    avatar_color: String,
}

/// How these people appear in a space. Whoever does not exist is left out.
pub(super) fn profiles(
    connection: &Connection,
    space_id: SpaceId,
    user_ids: &[Value],
) -> Result<BTreeMap<String, Profile>, Refused> {
    let ids: Vec<_> = user_ids
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|id| id.parse::<UserId>().ok())
        .map(|id| id.get().cast_signed())
        .collect();
    let ids = Value::from(ids).to_string();

    let found = connection
        .prepare_cached(&format!(
            "SELECT {PROFILE_COLUMNS}, member.nickname FROM users \
               LEFT JOIN space_members AS member ON member.user_id = users.id AND member.space_id = ?1 \
             WHERE users.id IN (SELECT value FROM json_each(?2))"
        ))?
        .query_map((space_id, ids), |row| {
            Ok((ProfileRow::read(row, 0)?, row.get(PROFILE_WIDTH)?))
        })?
        .map(|row| {
            let (row, nickname): (ProfileRow, Option<String>) = row?;
            let nickname = nickname.filter(|_| !row.is_deleted());
            let display_name = row.shown_name().to_owned();
            let player = Player::new(row);
            Ok((
                player.id.to_string(),
                Profile {
                    user_id: player.id,
                    username: player.username,
                    display_name,
                    nickname,
                    avatar_url: player.avatar.map(address_of),
                    avatar_color: player.avatar_color.unwrap_or_default(),
                },
            ))
        })
        .collect::<rusqlite::Result<_>>()?;
    Ok(found)
}

fn address_of(avatar: String) -> String {
    let is_address = ["http://", "https://", "/"]
        .iter()
        .any(|start| avatar.starts_with(start));
    if is_address {
        avatar
    } else {
        format!("/api/uploads/{avatar}")
    }
}

impl App {
    /// Who has played a game how well in a space, for a person who is in it.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, or `invalid_body` for a page that cannot be.
    pub async fn game_ranking(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        game_id: String,
        page: Page,
    ) -> Result<Ranking> {
        self.require_player(user_id, space_id)?;
        let ranking = self
            .store
            .read(move |connection| load_ranking(connection, &game_id, space_id, user_id, page))
            .await;
        match ranking {
            Ok(ranking) => Ok(ranking.map(|row| row.view(&self.presence))),
            Err(Refused::Invalid(_)) => Err(ErrorCode::InvalidBody.into()),
            Err(Refused::Store(error)) => Err(error.into()),
        }
    }
}
