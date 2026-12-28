//! Previews of the links in messages.

mod links;
mod page;

use std::{io::Cursor, time::Duration};

use futures_util::future::join_all;
use serde::Serialize;
use tokio::time::timeout;
use veyvox_domain::ids::{ConversationId, ItemId, MessageId, UserId};
use veyvox_protocol::{Embed, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{Connection, OptionalExtension},
};

pub use self::links::PLAYERS;
use self::{
    links::{Kind, Player},
    page::Page,
};
use crate::{App, Conversation, Failure, Result, clock, hub::Audience, images, outbound::Wish};

/// How long a page may take, from the question to its last byte.
const PAGE_TIME: Duration = Duration::from_secs(5);
/// The largest page that is read.
const MAX_PAGE: usize = 512_000;
/// How long a picture may take to say how large it is.
const PICTURE_TIME: Duration = Duration::from_secs(3);
/// Enough of a picture to know its size.
const PICTURE_START: usize = 32 * 1024;

/// What a page, or a file on the web, says about itself. For tools of the web client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkMetadata {
    title: Option<String>,
    description: Option<String>,
    image: Option<String>,
    site_name: Option<String>,
    url: String,
    /// Only of a file with a picture, a video or a sound.
    #[serde(skip_serializing_if = "Option::is_none")]
    content_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_height: Option<i64>,
}

/// What a link leads to.
enum Found {
    Media(Kind, String),
    Page(Page),
}

/// A preview that is not stored yet.
#[derive(Debug, Clone, PartialEq)]
struct Preview {
    url: String,
    kind: Kind,
    player: Option<Player>,
    title: Option<String>,
    description: Option<String>,
    image: Option<String>,
    size: Option<(i64, i64)>,
}

impl App {
    /// Looks up the links of a message in the background and tells whoever sees it.
    pub fn resolve_embeds(
        &self,
        conversation_id: ConversationId,
        message_id: MessageId,
        content: Option<&str>,
    ) {
        let Some(content) = content else {
            return;
        };
        let links: Vec<_> = links::links_in(content)
            .into_iter()
            .map(str::to_owned)
            .collect();
        if links.is_empty() {
            return;
        }

        let (app, content) = (self.clone(), content.to_owned());
        self.runtime.spawn(async move {
            // A few messages at a time: whoever writes chooses who is asked.
            let _turn = app.previews.acquire().await;
            let previews = join_all(links.into_iter().map(|link| app.preview(link))).await;
            let previews: Vec<_> = previews.into_iter().flatten().collect();
            if previews.is_empty() {
                return;
            }

            let stored = app
                .store_previews(conversation_id, message_id, content, previews)
                .await;
            if let Err(failure) = stored {
                tracing::error!(%failure, "the previews of a message cannot be stored");
            }
        });
    }

    /// What a link of somebody leads to, as far as it says so.
    ///
    /// # Errors
    ///
    /// Refuses too many questions with `rate_limited`.
    pub async fn link_metadata(
        &self,
        user_id: UserId,
        url: String,
    ) -> Result<Option<LinkMetadata>> {
        self.link_questions.take(user_id)?;

        Ok(self.look_at(&url).await.map(|found| {
            let (page, content_type) = match found {
                Found::Page(page) => (page, None),
                Found::Media(_, content_type) => (Page::default(), Some(content_type)),
            };
            LinkMetadata {
                title: page.title,
                description: page.description,
                image: page.image,
                site_name: page.site_name,
                url,
                content_type,
                image_width: page.image_width,
                image_height: page.image_height,
            }
        }))
    }

    /// The preview of a link, `None` if there is nothing to show.
    async fn preview(&self, url: String) -> Option<Preview> {
        let mut preview = Preview {
            kind: Kind::Page,
            player: None,
            title: None,
            description: None,
            image: None,
            size: None,
            url,
        };

        if let Some(kind) = links::media_kind(&preview.url) {
            preview.kind = kind;
        } else {
            if let Some(player) = links::player(&preview.url) {
                preview.kind = player.kind;
                if let Some((image, width, height)) = &player.picture {
                    preview.image = Some(image.clone());
                    preview.size = Some((*width, *height));
                }
                preview.player = Some(player);
            }
            match self.look_at(&preview.url).await {
                Some(Found::Media(kind, _)) => preview.kind = kind,
                Some(Found::Page(page)) => preview.describe(page),
                None => {}
            }
            if preview.kind == Kind::Page && preview.title.is_none() {
                return None;
            }
        }

        if preview.kind == Kind::Image {
            preview.size = self.picture_size(&preview.url).await;
            preview.image = Some(preview.url.clone());
        }
        Some(preview)
    }

    async fn look_at(&self, url: &str) -> Option<Found> {
        let look = async {
            let answer = self
                .outbound
                .get(url, Wish::default())
                .await
                .inspect_err(|error| tracing::debug!(%error, "a link has no preview"))
                .ok()
                .filter(super::outbound::Answer::is_success)?;

            let content_type = answer.content_type().to_owned();
            let kind = match content_type.split('/').next() {
                Some("image") => Some(Kind::Image),
                Some("video") => Some(Kind::Video),
                Some("audio") => Some(Kind::Audio),
                _ => None,
            };
            if let Some(kind) = kind {
                return Some(Found::Media(kind, content_type));
            }

            let from = answer.url().clone();
            let body = answer.body(MAX_PAGE).await?;
            Some(Found::Page(Page::read(
                &String::from_utf8_lossy(&body),
                &from,
            )))
        };
        timeout(PAGE_TIME, look).await.ok()?
    }

    /// How large a picture on the web appears.
    async fn picture_size(&self, url: &str) -> Option<(i64, i64)> {
        let wish = Wish {
            accept: Some("image/*"),
            first: Some(PICTURE_START),
            ..Wish::default()
        };
        let start = async {
            let answer = self.outbound.get(url, wish).await.ok()?;
            if !answer.is_success() {
                return None;
            }
            answer.start_of_body(PICTURE_START).await
        };

        let start = timeout(PICTURE_TIME, start).await.ok()??;
        let look = images::look(Cursor::new(start)).ok()?;
        Some((look.width.into(), look.height.into()))
    }

    async fn store_previews(
        &self,
        conversation_id: ConversationId,
        message_id: MessageId,
        content: String,
        previews: Vec<Preview>,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                if !still_says(write, message_id, &content)? {
                    return Ok(());
                }
                let is_dm = match app.facts.conversation(conversation_id) {
                    Some(Conversation::Channel(..)) => false,
                    Some(Conversation::Dm(_)) => true,
                    None => return Ok(()),
                };

                write.execute("DELETE FROM embeds WHERE message_id = ?1", [message_id])?;
                let mut embeds = cards(write, message_id)?;
                for preview in previews {
                    let id = app.ids.next(ItemId::new);
                    let mut embed = preview.into_embed(id);
                    insert(write, message_id, id, &embed)?;
                    if is_dm {
                        embed.dm_message_id = Some(message_id);
                    } else {
                        embed.message_id = Some(message_id);
                    }
                    embeds.push(embed);
                }

                if is_dm {
                    let event = ServerEvent::DmEmbedsResolved {
                        message_id,
                        dm_channel_id: conversation_id,
                        embeds,
                    };
                    app.announce(write, Audience::Dm(conversation_id), event);
                } else {
                    let event = ServerEvent::EmbedsResolved {
                        message_id,
                        channel_id: conversation_id,
                        embeds,
                    };
                    app.announce(write, Audience::Channel(conversation_id), event);
                }
                Ok::<_, Failure>(())
            })
            .await
    }
}

impl Preview {
    fn describe(&mut self, page: Page) {
        self.title = page.title;
        self.description = page.description;
        self.image = page.image.or_else(|| self.image.take());
        self.size = self.size.or(page.image_width.zip(page.image_height));
    }

    fn into_embed(self, id: ItemId) -> Embed {
        let (provider, embed_url) = self
            .player
            .map(|player| (player.provider.to_owned(), player.url))
            .unzip();

        Embed {
            id: id.into(),
            message_id: None,
            dm_message_id: None,
            url: self.url,
            embed_type: self.kind.as_str().to_owned(),
            provider,
            title: self.title,
            description: self.description,
            image: self.image,
            embed_url,
            width: self.size.map(|(width, _)| width),
            height: self.size.map(|(_, height)| height),
            color: None,
            created_at: clock::now(),
            card: serde_json::Map::new(),
        }
    }
}

/// Whether the message is there and nobody changed it since its links were read. If
/// somebody did, its new links are being looked at.
fn still_says(connection: &Connection, id: MessageId, content: &str) -> Result<bool> {
    let now: Option<Option<String>> = connection
        .prepare_cached("SELECT content FROM messages WHERE id = ?1")?
        .query_row([id], |row| row.get(0))
        .optional()?;
    Ok(now.flatten().as_deref() == Some(content))
}

/// The cards a webhook sent with its message. Clients replace all previews of a message
/// with the ones of the event, so it has to repeat them.
fn cards(connection: &Connection, id: MessageId) -> Result<Vec<Embed>> {
    let cards: Option<String> = connection
        .prepare_cached("SELECT embeds FROM webhook_messages WHERE message_id = ?1")?
        .query_row([id], |row| row.get(0))
        .optional()?;
    Ok(cards.map_or_default(|cards| serde_json::from_str(&cards).unwrap_or_default()))
}

fn insert(write: &Write<'_>, message_id: MessageId, id: ItemId, embed: &Embed) -> Result<()> {
    write
        .prepare_cached(
            "INSERT INTO embeds (id, message_id, url, embed_type, provider, title, description, image, embed_url, \
                                 width, height, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?
        .execute((
            id,
            message_id,
            &embed.url,
            &embed.embed_type,
            &embed.provider,
            &embed.title,
            &embed.description,
            &embed.image,
            &embed.embed_url,
            embed.width,
            embed.height,
            embed.created_at,
        ))?;
    Ok(())
}
