//! How often the server may be asked.
//!
//! What costs nothing yet, such as reading headers, is limited by address and
//! generously, because many people can share one. Everything after signing in is
//! limited by account.

use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Request, State},
    middleware::Next,
    response::{IntoResponse, Response},
};
use veyvox_domain::ids::UserId;
use veyvox_protocol::RateLimitScope;
use veyvox_services::{Refusal, limits::Limit};

use super::{Failed, client_address::Client};
use crate::Server;

/// What a path is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Family {
    Api,
    Files,
    Uploads,
    Socket,
    Health,
}

impl Family {
    fn of(path: &str) -> Self {
        const FILES: [&str; 4] = [
            "/api/uploads/",
            "/api/game-icons/assets/",
            "/api/games/",
            "/api/stickers/assets/",
        ];

        match path {
            "/api/health" => Self::Health,
            "/ws" => Self::Socket,
            _ if path == "/api/files" || path.starts_with("/api/files/") => Self::Uploads,
            _ if !path.starts_with("/api/")
                || FILES.iter().any(|files| path.starts_with(files)) =>
            {
                Self::Files
            }
            _ => Self::Api,
        }
    }
}

/// Every limit of the HTTP side.
pub struct HttpLimits {
    enabled: bool,
    api: Limit<Client>,
    files: Limit<Client>,
    uploads: Limit<Client>,
    socket: Limit<Client>,
    health: Limit<Client>,
    reads: Limit<UserId>,
    writes: Limit<UserId>,
    visitors: Limit<Client>,
    sign_ins: Limit<Client>,
    sign_ups: Limit<Client>,
    lookups: Limit<Client>,
    people: Limit<UserId>,
    invites: Limit<UserId>,
    searches: Limit<UserId>,
    webhooks: Limit<Client>,
    reports: Limit<Client>,
    violations: Limit<Client>,
}

impl HttpLimits {
    pub(crate) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            api: per_minute(5000),
            files: per_minute(12_000),
            uploads: per_minute(6000),
            socket: per_minute(300),
            health: per_minute(120),
            reads: per_minute(1200),
            writes: per_minute(600),
            visitors: per_minute(600),
            sign_ins: Limit::new(120, 1.0),
            sign_ups: Limit::new(10, 10.0 / 120.0),
            lookups: per_minute(30),
            people: per_minute(30),
            invites: per_minute(30),
            searches: Limit::new(60, 2.0),
            webhooks: per_minute(120),
            reports: per_minute(12),
            violations: per_minute(200),
        }
    }

    /// Something an account asks.
    pub(crate) fn account(&self, user_id: UserId, reads: bool) -> Result<(), Refusal> {
        self.check(if reads { &self.reads } else { &self.writes }, user_id)
            .map_err(|refusal| refusal.of(RateLimitScope::Http))
    }

    /// Something anybody can ask.
    pub(crate) fn visitor(&self, client: Client) -> Result<(), Refusal> {
        self.check(&self.visitors, client)
            .map_err(|refusal| refusal.of(RateLimitScope::Http))
    }

    /// An attempt to sign in.
    pub(crate) fn sign_in(&self, client: Client) -> Result<(), Refusal> {
        self.check(&self.sign_ins, client)
    }

    /// An attempt to sign up.
    pub(crate) fn sign_up(&self, client: Client) -> Result<(), Refusal> {
        self.check(&self.sign_ups, client)
    }

    /// A question about a name or an invite, which could be a search for one.
    pub(crate) fn lookup(&self, client: Client) -> Result<(), Refusal> {
        self.check(&self.lookups, client)
    }

    /// Looking for people one does not know yet.
    pub(crate) fn search_people(&self, user_id: UserId) -> Result<(), Refusal> {
        self.check(&self.people, user_id)
    }

    /// A search, which reads every message of a conversation: enough for typing, and
    /// too little to keep the database busy.
    pub(crate) fn search_messages(&self, user_id: UserId) -> Result<(), Refusal> {
        self.check(&self.searches, user_id)
    }

    /// An invite sent to a friend.
    pub(crate) fn invite(&self, user_id: UserId) -> Result<(), Refusal> {
        self.check(&self.invites, user_id)
    }

    /// Something posted through a webhook, or a guess at its token.
    pub(crate) fn webhook(&self, client: Client) -> Result<(), Refusal> {
        self.check(&self.webhooks, client)
    }

    /// A client that says what went wrong.
    pub(crate) fn report(&self, client: Client) -> Result<(), Refusal> {
        self.check(&self.reports, client)
    }

    /// A browser that says what it refused to load.
    pub(crate) fn violation(&self, client: Client) -> Result<(), Refusal> {
        self.check(&self.violations, client)
    }

    fn admit(&self, family: Family, client: Client) -> Result<(), Refusal> {
        let limit = match family {
            Family::Api => &self.api,
            Family::Files => &self.files,
            Family::Uploads => &self.uploads,
            Family::Socket => &self.socket,
            Family::Health => &self.health,
        };
        self.check(limit, client)
            .map_err(|refusal| refusal.of(RateLimitScope::Transport))
    }

    fn check<K: Eq + std::hash::Hash>(&self, limit: &Limit<K>, key: K) -> Result<(), Refusal> {
        if self.enabled {
            limit.take(key)
        } else {
            Ok(())
        }
    }
}

fn per_minute<K: Eq + std::hash::Hash>(count: u32) -> Limit<K> {
    Limit::new(count, f64::from(count) / 60.0)
}

/// Lets a request in, and notes who sent it.
pub async fn admit(
    State(server): State<Server>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut request: Request,
    next: Next,
) -> Response {
    let client = server.config.proxies.client(peer.ip(), request.headers());
    if let Err(refusal) = server
        .limits
        .admit(Family::of(request.uri().path()), client)
    {
        return Failed::from(refusal).into_response();
    }

    request.extensions_mut().insert(client);
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("/api/health", Family::Health)]
    #[case("/ws", Family::Socket)]
    #[case("/api/files/abc", Family::Uploads)]
    #[case("/api/uploads/a.png", Family::Files)]
    #[case("/assets/index.js", Family::Files)]
    #[case("/api/games/juno/v/1.0.0/assets/index.js", Family::Files)]
    #[case("/api/channels/1/messages", Family::Api)]
    fn a_path_belongs_to_a_family(#[case] path: &str, #[case] expected: Family) {
        assert_eq!(Family::of(path), expected);
    }
}
