//! A space with an owner, a moderator and a member, none of whom administers the
//! instance, so that only what their roles say counts.

use serde_json::{Value, json};
use veyvox_domain::{ids::SpaceId, permissions::Permissions};
use veyvox_store::StoreError;

use crate::common::{Person, Socket, TestServer};

pub struct Place {
    pub server: TestServer,
    /// Administers the instance and is not in the space.
    pub admin: Person,
    pub owner: Person,
    /// Has the role [`Place::role`].
    pub moderator: Person,
    pub bob: Person,
    pub id: String,
    pub role: String,
    pub text: String,
    pub voice: String,
    pub text_category: String,
    pub voice_category: String,
}

/// The id of something in an answer.
#[track_caller]
pub fn id_of(value: &Value) -> String {
    value["id"].as_str().unwrap().to_owned()
}

impl Place {
    /// The moderator's role is at position 5 and has `permissions`.
    pub async fn new(permissions: Permissions) -> Self {
        Self::on(TestServer::start().await, permissions).await
    }

    /// The same on a server that was started for it.
    pub async fn on(server: TestServer, permissions: Permissions) -> Self {
        let admin = server.person("admin").await;
        let owner = server.person("alice").await;
        let moderator = server.person("mallory").await;
        let bob = server.person("bob").await;

        let id = id_of(
            &owner
                .post("/api/spaces", &json!({ "name": "Here" }))
                .await
                .ok(),
        );
        server.join(&moderator, &id).await;
        server.join(&bob, &id).await;
        let space = owner.get(&format!("/api/spaces/{id}")).await.ok();

        let mut place = Self {
            text: id_of(&space["channels"][0]),
            voice: id_of(&space["channels"][1]),
            text_category: id_of(&space["categories"][0]),
            voice_category: id_of(&space["categories"][1]),
            server,
            admin,
            owner,
            moderator,
            bob,
            id,
            role: String::new(),
        };
        place.role = place.add_role(5, permissions).await;
        place.assign(&place.moderator, &place.role).await;
        place
    }

    /// Changes the database behind the back of the API.
    pub async fn sql(&self, sql: String) {
        let (app, space_id) = (self.server.app.clone(), self.id.parse::<SpaceId>().unwrap());
        let changed = self.server.app.store.write(move |write| {
            write.execute_batch(&sql).map_err(StoreError::from)?;
            app.facts.refresh_space(write, space_id)
        });
        changed.await.unwrap();
    }

    /// A number the database has.
    pub async fn number(&self, sql: String) -> i64 {
        let read = self.server.app.store.read(move |connection| {
            connection
                .query_row(&sql, [], |row| row.get(0))
                .map_err(StoreError::from)
        });
        read.await.unwrap()
    }

    pub async fn add_role(&self, position: i64, permissions: Permissions) -> String {
        let id = self
            .server
            .app
            .ids
            .next(veyvox_domain::ids::RoleId::new)
            .to_string();
        self.sql(format!(
            "INSERT INTO roles (id, space_id, name, position, permissions, created_at) \
             VALUES ({id}, {}, 'role', {position}, {}, 0)",
            self.id,
            permissions.bits()
        ))
        .await;
        id
    }

    pub async fn assign(&self, person: &Person, role: &str) {
        self.sql(format!(
            "INSERT INTO member_roles (space_id, user_id, role_id) VALUES ({}, {}, {role})",
            self.id, person.id
        ))
        .await;
    }

    /// Hides a channel from everybody without a role, as the owner.
    pub async fn hide(&self, channel: &str) {
        self.set(
            &self.owner,
            channel,
            "role",
            &self.id,
            Permissions::empty(),
            Permissions::VIEW_CHANNEL,
        )
        .await
        .ok();
    }

    /// Sets an override of a channel.
    pub async fn set(
        &self,
        person: &Person,
        channel: &str,
        kind: &str,
        target: &str,
        allow: Permissions,
        deny: Permissions,
    ) -> crate::common::Answer {
        person
            .put(
                &format!("/api/channels/{channel}/overrides"),
                &json!({ "targetType": kind, "targetId": target, "allow": allow, "deny": deny }),
            )
            .await
    }

    pub async fn write(&self, person: &Person, channel: &str, content: &str) -> String {
        id_of(
            &person
                .post(
                    &format!("/api/channels/{channel}/messages"),
                    &json!({ "content": content }),
                )
                .await
                .ok(),
        )
    }

    /// Makes a direct conversation: of two, or a group that the first one owns.
    pub async fn dm(&self, people: &[&Person]) -> String {
        let app = self.server.app.clone();
        let id = app.ids.next(veyvox_domain::ids::ConversationId::new);
        let owner = if people.len() > 2 {
            &people[0].id
        } else {
            "NULL"
        };
        let members: Vec<_> = people
            .iter()
            .map(|person| format!("({id}, {}, 0)", person.id))
            .collect();
        let sql = format!(
            "INSERT INTO conversations (id, kind) VALUES ({id}, 'dm'); \
             INSERT INTO dm_channels (id, owner_id, created_at) VALUES ({id}, {owner}, 0); \
             INSERT INTO dm_members (dm_channel_id, user_id, closed) VALUES {}",
            members.join(", ")
        );
        let changed = self.server.app.store.write(move |write| {
            write.execute_batch(&sql).map_err(StoreError::from)?;
            app.facts.refresh_dm(write, id)
        });
        changed.await.unwrap();
        id.to_string()
    }

    /// Writes into a direct conversation. How that is done is not what these tests are
    /// about.
    pub async fn write_dm(&self, person: &Person, dm: &str, content: &str) -> String {
        let id = self
            .server
            .app
            .ids
            .next(veyvox_domain::ids::MessageId::new)
            .to_string();
        self.sql(format!(
            "INSERT INTO messages (id, conversation_id, user_id, content, created_at) \
             VALUES ({id}, {dm}, {}, '{content}', 1)",
            person.id
        ))
        .await;
        id
    }

    /// Deletes an account, as far as others notice.
    pub async fn delete_account(&self, person: &Person) {
        let (app, user_id) = (self.server.app.clone(), person.id.parse().unwrap());
        let changed = self.server.app.store.write(move |write| {
            write
                .execute("UPDATE users SET is_deleted = 1 WHERE id = ?1", [user_id])
                .map_err(StoreError::from)?;
            app.facts.refresh_account(write, user_id)
        });
        changed.await.unwrap();
    }
}

/// Everything that came until now, without what only says who is there.
pub async fn heard(socket: &mut Socket) -> Vec<Value> {
    let mut events = socket.drain().await;
    events.retain(|event| event["type"] != "presence_update");
    events
}

/// The types of these events.
pub fn types(events: &[Value]) -> Vec<&str> {
    events
        .iter()
        .map(|event| event["type"].as_str().unwrap())
        .collect()
}
