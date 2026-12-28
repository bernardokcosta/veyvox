//! Telling people what a change of the permissions did to what they see.

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

use veyvox_domain::{
    ids::{ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{Channel, ServerEvent};
use veyvox_store::Write;

use crate::{
    App, Result, facts::Space, hub::Audience, messages::unread::can_count,
    spaces::view::load_channel,
};

impl App {
    /// Brings the facts about a space up to date, and tells everybody in it what became
    /// of `ids` for them: a channel they see now is new to them, one they no longer see
    /// is gone, and one they keep has other permissions. Whoever neither saw nor sees a
    /// channel hears nothing of it.
    pub(super) fn refresh_visibility(
        &self,
        write: &mut Write<'_>,
        space: &Space,
        ids: &[ConversationId],
    ) -> Result<()> {
        let channels = ids
            .iter()
            .filter_map(|id| load_channel(write, space, *id).transpose())
            .collect::<Result<Vec<_>>>()?;

        self.refresh_and_tell(write, space.id, move |app, before, after| {
            for mut channel in channels {
                channel.is_private = after.is_private(channel.id);
                app.tell_visibility(before, after, &channel);
            }
        })
    }

    /// Brings the facts about a space up to date, and calls `tell` with the space
    /// before and after. The space before is looked up when the change is stored,
    /// because changes that were made just before are only known from then on.
    pub(super) fn refresh_and_tell(
        &self,
        write: &mut Write<'_>,
        space_id: SpaceId,
        tell: impl FnOnce(&Self, &Space, &Space) + Send + 'static,
    ) -> Result<()> {
        let before = Arc::new(OnceLock::new());

        let (app, known) = (self.clone(), Arc::clone(&before));
        write.after_commit(move || {
            if let Some(space) = app.facts.space(space_id) {
                let _ = known.set(space);
            }
        });
        self.facts.refresh_space(write, space_id)?;

        let app = self.clone();
        write.after_commit(move || {
            if let (Some(before), Some(after)) = (before.get(), app.facts.space(space_id)) {
                tell(&app, before, &after);
                app.tell_newly_readable(before, &after);
            }
            app.voice_access_changed(space_id);
        });
        Ok(())
    }

    fn tell_visibility(&self, before: &Space, after: &Space, channel: &Channel) {
        let (id, space_id) = (channel.id, after.id);

        self.hub
            .publish_each(&Audience::Space(space_id), |user_id| {
                let is_admin = self.facts.is_admin(user_id);
                let own = after.permissions_in(id, user_id, is_admin);
                let mine = || Channel {
                    my_permissions: Some(own),
                    ..channel.clone()
                };

                match (before.can_view(id, user_id, is_admin), sees(own)) {
                    (true, true) => Some(ServerEvent::ChannelUpdated {
                        channel: mine(),
                        space_id,
                    }),
                    (false, true) => Some(ServerEvent::ChannelCreated {
                        channel: mine(),
                        space_id,
                    }),
                    (true, false) => Some(ServerEvent::ChannelDeleted {
                        channel_id: id,
                        space_id,
                    }),
                    (false, false) => None,
                }
            });
    }

    /// Tells people how much there is to read where they could not read before, which
    /// their clients cannot know.
    fn tell_newly_readable(&self, before: &Space, after: &Space) {
        let mut readable: HashMap<UserId, Vec<ConversationId>> = HashMap::new();
        for user_id in self.hub.present(&Audience::Space(after.id)) {
            let is_admin = self.facts.is_admin(user_id);
            let is_new = |id: &ConversationId| {
                can_count(after.permissions_in(*id, user_id, is_admin))
                    && !can_count(before.permissions_in(*id, user_id, is_admin))
            };
            let ids: Vec<_> = after.channels.keys().copied().filter(is_new).collect();
            if !ids.is_empty() {
                readable.insert(user_id, ids);
            }
        }
        if readable.is_empty() {
            return;
        }

        let app = self.clone();
        self.runtime.spawn(async move {
            for (user_id, ids) in readable {
                match app.count_unread(user_id, ids).await {
                    Ok(counts) => app.hub.tell(user_id, &counts),
                    Err(error) => tracing::warn!(%error, "cannot count what is unread"),
                }
            }
        });
    }
}

const fn sees(permissions: Permissions) -> bool {
    permissions.allows(Permissions::VIEW_CHANNEL)
}

/// The channels somebody sees, with what they may do in each.
pub(super) fn channels_for(
    channels: &[Channel],
    space: &Space,
    user_id: UserId,
    is_admin: bool,
) -> Vec<Channel> {
    channels
        .iter()
        .filter_map(|channel| {
            let own = space.permissions_in(channel.id, user_id, is_admin);
            sees(own).then(|| Channel {
                my_permissions: Some(own),
                ..channel.clone()
            })
        })
        .collect()
}
