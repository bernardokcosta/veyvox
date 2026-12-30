//! An instance with people, channels and a history, all made up.

use std::{fs, path::Path};

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use veyvox_domain::ids::{ConversationId, MessageId, SpaceId, UserId};
use veyvox_protocol::{
    RegisterRequest, Space, Terms, VEYVOX_TERMS,
    channels::CreateChannel,
    spaces::{CreateSpace, JoinSpace},
};
use veyvox_services::{App, clock};
use veyvox_store::StoreError;

/// Messages stored in one change.
const AT_ONCE: usize = 1000;
/// People in a small space of their own, beside the one that everybody is in.
const GROUP: usize = 10;
/// Voice channels, for benchmarks of calls.
const VOICE_CHANNELS: usize = 10;

pub struct Amount {
    pub people: usize,
    pub channels: usize,
    pub messages: usize,
    pub seed: u32,
}

/// Fills a new directory and says who and what is in it.
pub async fn run(directory: &Path, secret: String, amount: &Amount) -> Result<Value> {
    ensure!(
        amount.people > 0 && amount.channels > 0,
        "nobody would be there"
    );
    // Fails if there is anything already: this never touches data of somebody.
    fs::create_dir(directory)
        .with_context(|| format!("{} has to be a new directory", directory.display()))?;
    let app = super::open(directory, secret).await?;

    let mut people = Vec::new();
    for index in 0..amount.people {
        let request = RegisterRequest {
            username: format!("person{index}"),
            password: format!("password of {index}"),
            display_name: None,
            avatar_color: None,
            invite_token: None,
            accepted_terms: Terms {
                veyvox: VEYVOX_TERMS,
                server: 0,
            },
        };
        let answer = app.sign_up(request).await?;
        people.push((answer.user.id, answer.token));
    }

    let space = make_space(&app, "Benchmark", &people).await?;
    let mut groups = Vec::new();
    for group in people.chunks(GROUP) {
        let small = make_space(&app, "Group", group).await?;
        groups.push(make_channel(&app, group[0].0, small.id, "text", "group").await?);
    }

    let mut channels = Vec::new();
    let mut voice_channels = Vec::new();
    for (count, kind, ids) in [
        (amount.channels, "text", &mut channels),
        (VOICE_CHANNELS, "voice", &mut voice_channels),
    ] {
        for index in 0..count {
            let name = format!("{kind}-{index}");
            ids.push(make_channel(&app, people[0].0, space.id, kind, &name).await?);
        }
    }

    let ids: Vec<_> = people.iter().map(|(id, _)| *id).collect();
    write_history(&app, &ids, &channels, amount).await?;

    let people: Vec<_> = people
        .iter()
        .enumerate()
        .map(|(index, (id, token))| {
            json!({ "id": id, "token": token, "groupChannelId": groups[index / GROUP] })
        })
        .collect();
    Ok(json!({
        "spaceId": space.id,
        "channelIds": channels,
        "voiceChannelIds": voice_channels,
        "messages": amount.messages,
        "people": people,
    }))
}

/// A space that all of these people are in. The first one owns it.
async fn make_space(app: &App, name: &str, people: &[(UserId, String)]) -> Result<Space> {
    let owner = people[0].0;
    let request = CreateSpace {
        name: name.to_owned(),
        ..CreateSpace::default()
    };
    let space = app.create_space(owner, request).await?;
    let invite = app.invite_code(owner, space.id).await?;
    for (user_id, _) in &people[1..] {
        let request = JoinSpace {
            invite_code: Some(invite.clone()),
        };
        app.join_space(*user_id, None, request).await?;
    }
    Ok(space)
}

async fn make_channel(
    app: &App,
    owner: UserId,
    space_id: SpaceId,
    kind: &str,
    name: &str,
) -> Result<ConversationId> {
    let request = CreateChannel {
        name: name.to_owned(),
        kind: Some(kind.to_owned()),
        topic: None,
        category_id: None,
    };
    Ok(app.create_channel(owner, space_id, request).await?.id)
}

async fn write_history(
    app: &App,
    people: &[UserId],
    channels: &[ConversationId],
    amount: &Amount,
) -> Result<()> {
    let mut numbers = Numbers(amount.seed);
    let mut left = amount.messages;
    while left > 0 {
        let messages: Vec<_> = (0..left.min(AT_ONCE))
            .map(|_| Row {
                id: app.ids.next(MessageId::new),
                channel: channels[numbers.below(channels.len())],
                author: people[numbers.below(people.len())],
                content: text(&mut numbers),
                created_at: clock::now(),
            })
            .collect();
        left -= messages.len();
        app.store
            .write(move |write| {
                messages
                    .iter()
                    .try_for_each(|message| message.insert(write))
            })
            .await?;
    }
    Ok(())
}

/// A message as `Draft::insert` of the services stores it.
pub struct Row {
    pub id: MessageId,
    pub channel: ConversationId,
    pub author: UserId,
    pub content: String,
    pub created_at: i64,
}

impl Row {
    pub fn insert(
        &self,
        connection: &veyvox_store::rusqlite::Connection,
    ) -> Result<(), StoreError> {
        connection
            .prepare_cached(
                "INSERT INTO messages (id, conversation_id, user_id, reply_to_id, content, created_at) \
                 VALUES (?1, ?2, ?3, NULL, ?4, ?5)",
            )?
            .execute((
                self.id,
                self.channel,
                self.author,
                &self.content,
                self.created_at,
            ))?;
        Ok(())
    }
}

/// The same numbers for the same seed, on every computer and with every version.
pub struct Numbers(pub u32);

impl Numbers {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        // The high bits are the good ones.
        usize::try_from(self.0 >> 8).unwrap_or(usize::MAX) % limit
    }
}

/// Like people write: mostly a line, sometimes a page.
pub fn text(numbers: &mut Numbers) -> String {
    const WORDS: &str = "lorem ipsum dolor sit amet ";
    let length = if numbers.below(20) > 0 {
        10 + numbers.below(150)
    } else {
        500 + numbers.below(1500)
    };
    let mut text = WORDS.repeat(length.div_ceil(WORDS.len()));
    text.truncate(length);
    text.trim_end().to_owned()
}
