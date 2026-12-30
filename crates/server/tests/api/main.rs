//! The whole server, asked over HTTP and the WebSocket like a client does. One
//! program for every feature, because linking each of its own takes much longer.
#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "a test that cannot go on has failed"
)]

mod accounts;
mod administration;
mod bookmarks;
mod bot_commands;
mod bot_tokens;
mod bots;
mod channels;
mod common;
mod dm_messages;
mod dms;
mod files;
mod game_icons;
mod games;
mod headers;
mod interactions;
mod join_requests;
mod messages;
mod notification_settings;
mod operations;
mod overrides;
mod pins;
mod place;
mod play;
mod pokes;
mod previews;
mod push;
mod raw;
mod reactions;
mod read_states;
mod reports;
mod roles;
mod search;
mod settings;
mod social;
mod socket;
mod soundboard;
mod space_members;
mod spaces;
mod stickers;
mod storage;
mod storage_admin;
mod terms;
mod updates;
mod users;
mod voice;
mod webhooks;
