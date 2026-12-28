//! Inviting a friend to a space with a message.

use serde::{Deserialize, Serialize};
use url::Url;
use veyvox_domain::ids::{ConversationId, MessageId, SpaceId, UserId};
use veyvox_protocol::{ErrorCode, Message};
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use super::{live_account, system::SystemEvent};
use crate::{App, Failure, Result, accounts::AVATAR_COLORS, social::are_friends};

/// `POST /dm/space-invite`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteToSpace {
    /// Whom.
    #[serde(default)]
    pub target: Option<InviteTarget>,
    /// Where to.
    #[serde(default)]
    pub space_id: Option<SpaceId>,
    /// The code to join with.
    #[serde(default)]
    pub invite_code: Option<String>,
    /// The instance the space is on, which has to be this one.
    #[serde(default)]
    pub space_instance_origin: Option<String>,
}

/// Whom an invite is for.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteTarget {
    /// Which account.
    #[serde(default)]
    pub user_id: Option<UserId>,
}

/// An invite that was sent.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct SentInvite {
    pub dm_channel_id: ConversationId,
    pub message_id: MessageId,
    pub message: Message,
}

/// The space as it was when somebody was invited: whoever reads it later may not be
/// able to see the space itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SpaceSnapshot {
    space_name: String,
    icon: Option<String>,
    avatar_color: Option<String>,
    member_count: u32,
    description: Option<String>,
    instance_name: String,
}

impl App {
    /// Sends a friend an invite to a space, for which one needs the code and nothing
    /// else.
    ///
    /// # Errors
    ///
    /// Refuses with `not_a_friend`, and with `invite_invalid` a code that is not of
    /// this space on this instance.
    pub async fn invite_to_space(
        &self,
        user_id: UserId,
        request: InviteToSpace,
    ) -> Result<SentInvite> {
        let (Some(target), Some(space_id), Some(invite_code)) =
            (request.target, request.space_id, request.invite_code)
        else {
            return Err(ErrorCode::InvalidBody.into());
        };
        let invited_id = target.user_id.ok_or(ErrorCode::InvalidTarget)?;
        if invited_id == user_id {
            return Err(ErrorCode::CannotInviteSelf.into());
        }
        let origin = own_origin(
            &self.settings.public_origin,
            request.space_instance_origin.as_deref(),
        )?;

        let app = self.clone();
        self.store
            .write(move |write| {
                live_account(write, invited_id)?.ok_or(ErrorCode::UserNotFound)?;
                if !are_friends(write, user_id, invited_id)? {
                    return Err(ErrorCode::NotAFriend.into());
                }
                let snapshot = take_snapshot(write, space_id, &invite_code)?
                    .ok_or(ErrorCode::InviteInvalid)?;

                let (dm, _) = app.open_pair(write, user_id, invited_id)?;
                let content = SystemEvent::SpaceInvite {
                    space_id,
                    space_instance_origin: origin,
                    invite_code,
                    snapshot,
                }
                .content()?;
                let message = app.write_system_message(write, dm.id, user_id, content)?;
                app.deliver(write, &dm, user_id, &message)?;

                Ok::<_, Failure>(SentInvite {
                    dm_channel_id: dm.id,
                    message_id: message.id,
                    message,
                })
            })
            .await
            .inspect(|sent| self.push_message(&sent.message))
    }
}

/// The origin of this instance. A code of another one could happen to be one here too,
/// so an invite that names another is refused.
fn own_origin(own: &str, named: Option<&str>) -> Result<String> {
    let origin_of = |text: &str| Url::parse(text).ok().map(|url| url.origin());
    let own = origin_of(own).ok_or_else(|| Failure::Broken("the public origin".to_owned()))?;

    match named.filter(|named| !named.is_empty()) {
        Some(named) if origin_of(named).as_ref() != Some(&own) => {
            Err(ErrorCode::InviteInvalid.into())
        }
        _ => Ok(own.ascii_serialization()),
    }
}

fn take_snapshot(
    connection: &Connection,
    space_id: SpaceId,
    invite_code: &str,
) -> Result<Option<SpaceSnapshot>> {
    let snapshot = connection
        .prepare_cached(
            "SELECT name, icon, avatar_color, description, \
               (SELECT count(*) FROM space_members WHERE space_id = spaces.id), \
               (SELECT instance_name FROM instance_settings) \
             FROM spaces WHERE id = ?1 AND invite_code = ?2 AND name <> ''",
        )?
        .query_row((space_id, invite_code), |row| {
            Ok(SpaceSnapshot {
                space_name: row.get(0)?,
                icon: row.get(1)?,
                avatar_color: row
                    .get::<_, Option<String>>(2)?
                    .filter(|color| AVATAR_COLORS.contains(&color.as_str())),
                description: row.get(3)?,
                member_count: row.get(4)?,
                instance_name: row.get(5)?,
            })
        })
        .optional()?;
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::not_named(None, true)]
    #[case::empty(Some(""), true)]
    #[case::the_same(Some("https://chat.example.com/invite"), true)]
    #[case::with_the_usual_port(Some("https://chat.example.com:443"), true)]
    #[case::another_host(Some("https://example.com"), false)]
    #[case::another_scheme(Some("http://chat.example.com"), false)]
    #[case::no_address(Some("chat.example.com"), false)]
    fn an_invite_is_to_this_instance(#[case] named: Option<&str>, #[case] is_own: bool) {
        let origin = own_origin("https://chat.example.com/", named);

        assert_eq!(
            origin.ok().as_deref(),
            is_own.then_some("https://chat.example.com")
        );
    }
}
