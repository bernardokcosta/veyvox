-- Ids are snowflakes: they sort by age, and an INTEGER PRIMARY KEY is the row's
-- own position in the file. Every index carries it, so an index on
-- (conversation_id) is also in order of age.
--
-- Times are milliseconds since 1970. Flags are 0 or 1.

CREATE TABLE users (
  id INTEGER PRIMARY KEY,
  username TEXT NOT NULL UNIQUE,
  display_name TEXT,
  password_hash TEXT NOT NULL,
  avatar TEXT,
  banner TEXT,
  accent_color TEXT,
  avatar_color TEXT,
  bio TEXT,
  chosen_status TEXT NOT NULL DEFAULT 'online',
  custom_status TEXT,
  is_admin INTEGER NOT NULL DEFAULT 0,
  is_deleted INTEGER NOT NULL DEFAULT 0,
  discoverable INTEGER NOT NULL DEFAULT 1,
  show_activity INTEGER NOT NULL DEFAULT 1,
  developer_mode INTEGER NOT NULL DEFAULT 0,
  profile_updated_at INTEGER,
  password_changed_at INTEGER,
  is_bot INTEGER NOT NULL DEFAULT 0,
  bot_owner_id INTEGER,
  bot_activity TEXT,
  bot_requested_permissions INTEGER,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX users_by_bot_owner ON users (bot_owner_id) WHERE bot_owner_id IS NOT NULL;

CREATE TABLE friends (
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  friend_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (user_id, friend_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX friends_by_friend ON friends (friend_id);

CREATE TABLE friend_requests (
  id INTEGER PRIMARY KEY,
  from_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  to_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  status TEXT NOT NULL DEFAULT 'pending',
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX friend_requests_by_sender ON friend_requests (from_id);
CREATE INDEX friend_requests_by_receiver ON friend_requests (to_id);

-- Spaces

CREATE TABLE spaces (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  icon TEXT,
  banner TEXT,
  avatar_color TEXT,
  description TEXT,
  visibility TEXT NOT NULL DEFAULT 'private',
  invite_code TEXT UNIQUE,
  owner_id INTEGER NOT NULL REFERENCES users (id),
  owner_title TEXT,
  owner_color TEXT,
  owner_color_override INTEGER NOT NULL DEFAULT 0,
  owner_hoisted INTEGER NOT NULL DEFAULT 1,
  owner_crown INTEGER NOT NULL DEFAULT 0,
  owner_mentionable INTEGER NOT NULL DEFAULT 0,
  afk_channel_id INTEGER,
  afk_timeout_seconds INTEGER NOT NULL DEFAULT 300,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX spaces_by_owner ON spaces (owner_id);

CREATE TABLE space_members (
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  nickname TEXT,
  joined_at INTEGER NOT NULL,
  PRIMARY KEY (space_id, user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX space_members_by_user ON space_members (user_id);

-- The role with the id of the space is the one everybody has.
CREATE TABLE roles (
  id INTEGER PRIMARY KEY,
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  color TEXT,
  position INTEGER NOT NULL DEFAULT 0,
  permissions INTEGER NOT NULL DEFAULT 0,
  mentionable INTEGER NOT NULL DEFAULT 0,
  hoisted INTEGER NOT NULL DEFAULT 1,
  managed_bot_id INTEGER,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX roles_by_space ON roles (space_id);
CREATE UNIQUE INDEX roles_by_managed_bot ON roles (space_id, managed_bot_id) WHERE managed_bot_id IS NOT NULL;

CREATE TABLE member_roles (
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  role_id INTEGER NOT NULL REFERENCES roles (id) ON DELETE CASCADE,
  PRIMARY KEY (space_id, user_id, role_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX member_roles_by_user ON member_roles (user_id);
CREATE INDEX member_roles_by_role ON member_roles (role_id);

CREATE TABLE bans (
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  reason TEXT,
  banned_by INTEGER REFERENCES users (id),
  created_at INTEGER NOT NULL,
  PRIMARY KEY (space_id, user_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE join_requests (
  id INTEGER PRIMARY KEY,
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  message TEXT,
  status TEXT NOT NULL DEFAULT 'pending',
  decided_by INTEGER REFERENCES users (id),
  created_at INTEGER NOT NULL,
  decided_at INTEGER
) STRICT;
CREATE INDEX join_requests_by_space ON join_requests (space_id, status);
CREATE INDEX join_requests_by_user ON join_requests (user_id);

CREATE TABLE channel_categories (
  id INTEGER PRIMARY KEY,
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  position INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX channel_categories_by_space ON channel_categories (space_id);

CREATE TABLE category_overrides (
  category_id INTEGER NOT NULL REFERENCES channel_categories (id) ON DELETE CASCADE,
  target_type TEXT NOT NULL CHECK (target_type IN ('role', 'member')),
  target_id INTEGER NOT NULL,
  allow INTEGER NOT NULL DEFAULT 0,
  deny INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (category_id, target_type, target_id)
) STRICT, WITHOUT ROWID;

-- Conversations: whatever has messages. A channel of a space and a direct
-- message each have a row with the same id, so messages, reactions, pins and
-- read states exist once.

CREATE TABLE conversations (
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('channel', 'dm'))
) STRICT;

CREATE TABLE channels (
  id INTEGER PRIMARY KEY REFERENCES conversations (id) ON DELETE CASCADE,
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  category_id INTEGER,
  name TEXT NOT NULL,
  type TEXT NOT NULL,
  topic TEXT,
  position INTEGER NOT NULL DEFAULT 0,
  voice_bitrate_kbps INTEGER NOT NULL DEFAULT 128,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX channels_by_space ON channels (space_id);
CREATE INDEX channels_by_category ON channels (category_id) WHERE category_id IS NOT NULL;

-- A space that goes takes its conversations with it.
CREATE TRIGGER channels_delete_conversation AFTER DELETE ON channels BEGIN
  DELETE FROM conversations WHERE id = OLD.id;
END;

CREATE TABLE channel_overrides (
  channel_id INTEGER NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
  target_type TEXT NOT NULL CHECK (target_type IN ('role', 'member')),
  target_id INTEGER NOT NULL,
  allow INTEGER NOT NULL DEFAULT 0,
  deny INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (channel_id, target_type, target_id)
) STRICT, WITHOUT ROWID;

-- pair_key names the two people of a one-to-one conversation, so there is one.
CREATE TABLE dm_channels (
  id INTEGER PRIMARY KEY REFERENCES conversations (id) ON DELETE CASCADE,
  pair_key TEXT UNIQUE,
  owner_id INTEGER,
  name TEXT,
  icon TEXT,
  metadata_updated_at INTEGER NOT NULL DEFAULT 0,
  deleted_at INTEGER,
  created_at INTEGER NOT NULL
) STRICT;
CREATE TRIGGER dm_channels_delete_conversation AFTER DELETE ON dm_channels BEGIN
  DELETE FROM conversations WHERE id = OLD.id;
END;

CREATE TABLE dm_members (
  dm_channel_id INTEGER NOT NULL REFERENCES dm_channels (id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  closed INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (dm_channel_id, user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX dm_members_by_user ON dm_members (user_id);

CREATE TABLE sidebar_dms (
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  dm_channel_id INTEGER NOT NULL REFERENCES dm_channels (id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  PRIMARY KEY (user_id, dm_channel_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX sidebar_dms_by_channel ON sidebar_dms (dm_channel_id);

CREATE TABLE messages (
  id INTEGER PRIMARY KEY,
  conversation_id INTEGER NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
  user_id INTEGER REFERENCES users (id),
  reply_to_id INTEGER REFERENCES messages (id) ON DELETE SET NULL,
  type TEXT NOT NULL DEFAULT 'user',
  content TEXT,
  edited_at INTEGER,
  created_at INTEGER NOT NULL
) STRICT;
-- With the author, so that counting unread messages reads the index alone.
CREATE INDEX messages_by_conversation ON messages (conversation_id, id, user_id, type);
CREATE INDEX messages_with_mentions ON messages (conversation_id, id) WHERE instr(content, '@') > 0;
CREATE INDEX messages_by_user ON messages (user_id);
CREATE INDEX messages_by_reply ON messages (reply_to_id) WHERE reply_to_id IS NOT NULL;

CREATE TABLE message_send_keys (
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  client_id TEXT NOT NULL,
  conversation_id INTEGER NOT NULL,
  message_id INTEGER NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (user_id, client_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX message_send_keys_by_age ON message_send_keys (created_at);

CREATE TABLE attachments (
  id INTEGER PRIMARY KEY,
  message_id INTEGER REFERENCES messages (id) ON DELETE CASCADE,
  uploader_id INTEGER,
  filename TEXT NOT NULL,
  original_name TEXT NOT NULL,
  mimetype TEXT NOT NULL,
  size INTEGER NOT NULL,
  thumbnail_filename TEXT,
  width INTEGER,
  height INTEGER,
  duration REAL,
  playable INTEGER,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX attachments_by_message ON attachments (message_id);
CREATE INDEX attachments_by_file ON attachments (filename);
-- Every file that is about to go is looked for as a small picture too.
CREATE INDEX attachments_by_thumbnail ON attachments (thumbnail_filename) WHERE thumbnail_filename IS NOT NULL;

CREATE TABLE embeds (
  id INTEGER PRIMARY KEY,
  message_id INTEGER REFERENCES messages (id) ON DELETE CASCADE,
  url TEXT NOT NULL,
  embed_type TEXT NOT NULL,
  provider TEXT,
  title TEXT,
  description TEXT,
  image TEXT,
  embed_url TEXT,
  width INTEGER,
  height INTEGER,
  color TEXT,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX embeds_by_message ON embeds (message_id);

CREATE TABLE reactions (
  id INTEGER PRIMARY KEY,
  message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  emoji TEXT NOT NULL,
  created_at INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX reactions_by_message ON reactions (message_id, user_id, emoji);
CREATE INDEX reactions_by_user ON reactions (user_id);

CREATE TABLE pins (
  id INTEGER PRIMARY KEY,
  conversation_id INTEGER NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
  message_id INTEGER NOT NULL UNIQUE REFERENCES messages (id) ON DELETE CASCADE,
  pinned_by_id INTEGER,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX pins_by_conversation ON pins (conversation_id);

-- System messages of a direct message that announce a pin.
CREATE TABLE dm_pin_notices (
  message_id INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE
) STRICT;

CREATE TABLE pin_read_states (
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  conversation_id INTEGER NOT NULL REFERENCES conversations (id) ON DELETE CASCADE,
  seen_at INTEGER NOT NULL,
  PRIMARY KEY (user_id, conversation_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX pin_read_states_by_conversation ON pin_read_states (conversation_id);

CREATE TABLE read_states (
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  conversation_id INTEGER NOT NULL,
  last_read_message_id INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (user_id, conversation_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX read_states_by_conversation ON read_states (conversation_id);

-- A copy of the message, which outlives it.
CREATE TABLE message_bookmarks (
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  message_id INTEGER NOT NULL,
  channel_id INTEGER NOT NULL,
  space_id INTEGER,
  content TEXT,
  author_id INTEGER NOT NULL,
  author_name TEXT NOT NULL,
  space_name TEXT,
  channel_name TEXT,
  message_created_at INTEGER NOT NULL,
  created_at INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX message_bookmarks_by_message ON message_bookmarks (user_id, kind, message_id);
CREATE INDEX message_bookmarks_by_age ON message_bookmarks (user_id, created_at DESC, id DESC);
CREATE INDEX message_bookmarks_by_channel ON message_bookmarks (user_id, kind, channel_id);

CREATE TABLE bookmark_attachments (
  id INTEGER PRIMARY KEY,
  bookmark_id INTEGER NOT NULL REFERENCES message_bookmarks (id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  original_name TEXT NOT NULL,
  mimetype TEXT NOT NULL,
  size INTEGER NOT NULL,
  width INTEGER,
  height INTEGER,
  duration REAL,
  playable INTEGER,
  source_filename TEXT NOT NULL,
  source_thumbnail_filename TEXT,
  filename TEXT,
  thumbnail_filename TEXT,
  copy_status TEXT NOT NULL DEFAULT 'reference'
) STRICT;
CREATE INDEX bookmark_attachments_by_bookmark ON bookmark_attachments (bookmark_id);

-- What each person sets for themselves

CREATE TABLE notification_settings (
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  channel_id INTEGER REFERENCES channels (id) ON DELETE CASCADE,
  level TEXT,
  muted INTEGER NOT NULL DEFAULT 0,
  muted_until INTEGER,
  suppress_everyone INTEGER NOT NULL DEFAULT 0,
  suppress_roles INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX notification_settings_of_space ON notification_settings (user_id, space_id) WHERE channel_id IS NULL;
CREATE UNIQUE INDEX notification_settings_of_channel ON notification_settings (user_id, channel_id) WHERE channel_id IS NOT NULL;
CREATE INDEX notification_settings_by_space ON notification_settings (space_id);
CREATE INDEX notification_settings_by_channel ON notification_settings (channel_id) WHERE channel_id IS NOT NULL;

CREATE TABLE user_space_layout (
  user_id INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
  layout TEXT NOT NULL DEFAULT '[]',
  updated_at INTEGER NOT NULL
) STRICT;

CREATE TABLE space_folders (
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  name TEXT,
  color TEXT,
  position INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX space_folders_by_user ON space_folders (user_id);

CREATE TABLE space_folder_members (
  folder_id INTEGER NOT NULL REFERENCES space_folders (id) ON DELETE CASCADE,
  space_id INTEGER NOT NULL,
  position INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (folder_id, space_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE push_subscriptions (
  endpoint TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  p256dh TEXT NOT NULL,
  auth TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  registered_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX push_subscriptions_by_user ON push_subscriptions (user_id);

-- Voice

-- Messages about calls that are going on. What is left at the start was interrupted.
CREATE TABLE open_calls (
  message_id INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE
) STRICT;

CREATE TABLE voice_restrictions (
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  restriction_type TEXT NOT NULL,
  moderator_id INTEGER REFERENCES users (id),
  created_at INTEGER NOT NULL,
  PRIMARY KEY (space_id, user_id, restriction_type)
) STRICT, WITHOUT ROWID;

CREATE TABLE bot_seat_restrictions (
  channel_id INTEGER NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
  bot_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  restriction_type TEXT NOT NULL,
  moderator_id INTEGER REFERENCES users (id),
  created_at INTEGER NOT NULL,
  PRIMARY KEY (channel_id, bot_id, restriction_type)
) STRICT, WITHOUT ROWID;
CREATE INDEX bot_seat_restrictions_by_bot ON bot_seat_restrictions (bot_id);

CREATE TABLE soundboard_settings (
  space_id INTEGER PRIMARY KEY REFERENCES spaces (id) ON DELETE CASCADE,
  enabled INTEGER NOT NULL DEFAULT 1,
  allow_member_uploads INTEGER NOT NULL DEFAULT 1,
  max_duration_seconds REAL NOT NULL DEFAULT 30,
  max_sounds INTEGER NOT NULL DEFAULT 100
) STRICT;

CREATE TABLE soundboard_sounds (
  id INTEGER PRIMARY KEY,
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  uploader_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  emoji TEXT NOT NULL,
  filename TEXT NOT NULL,
  duration_seconds REAL NOT NULL,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX soundboard_sounds_by_space ON soundboard_sounds (space_id);

-- Bots and webhooks

CREATE TABLE bot_tokens (
  id TEXT PRIMARY KEY,
  bot_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  token_hash TEXT NOT NULL,
  name TEXT,
  created_at INTEGER NOT NULL,
  last_used_at INTEGER
) STRICT, WITHOUT ROWID;
CREATE INDEX bot_tokens_by_bot ON bot_tokens (bot_id);

CREATE TABLE bot_commands (
  id INTEGER PRIMARY KEY,
  bot_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  description TEXT NOT NULL,
  options TEXT NOT NULL DEFAULT '[]',
  required_permissions INTEGER,
  updated_at INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX bot_commands_by_name ON bot_commands (bot_id, name);

CREATE TABLE interactions (
  id TEXT PRIMARY KEY,
  bot_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  conversation_id INTEGER,
  command TEXT NOT NULL,
  options TEXT NOT NULL DEFAULT '{}',
  responses INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX interactions_by_expiry ON interactions (expires_at);

CREATE TABLE webhooks (
  id INTEGER PRIMARY KEY,
  channel_id INTEGER NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
  issuer_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  avatar TEXT,
  token_hash TEXT NOT NULL,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX webhooks_by_channel ON webhooks (channel_id);

-- What a webhook said and as whom; the webhook itself may be gone.
CREATE TABLE webhook_messages (
  message_id INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
  webhook_id INTEGER NOT NULL,
  webhook_name TEXT NOT NULL,
  name TEXT NOT NULL,
  avatar TEXT,
  mention_role_ids TEXT NOT NULL,
  embeds TEXT NOT NULL
) STRICT;

-- Stickers. Assets are named by the hash of their content; packs, their
-- versions and items by UUIDs.

CREATE TABLE sticker_assets (
  id TEXT PRIMARY KEY,
  created_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE personal_stickers (
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  sticker_id TEXT NOT NULL REFERENCES sticker_assets (id),
  name TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (user_id, sticker_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX personal_stickers_by_asset ON personal_stickers (sticker_id);

CREATE TABLE sticker_packs (
  id TEXT PRIMARY KEY,
  scope_type TEXT NOT NULL DEFAULT 'store',
  space_id INTEGER REFERENCES spaces (id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  description TEXT,
  creator_id INTEGER REFERENCES users (id) ON DELETE SET NULL,
  creator_name TEXT,
  cover_asset_id TEXT REFERENCES sticker_assets (id) ON DELETE SET NULL,
  current_version INTEGER NOT NULL DEFAULT 1,
  status TEXT NOT NULL DEFAULT 'draft',
  review_notes TEXT,
  reviewed_by INTEGER REFERENCES users (id) ON DELETE SET NULL,
  reviewed_at INTEGER,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX sticker_packs_by_status ON sticker_packs (status);
CREATE INDEX sticker_packs_by_creator ON sticker_packs (creator_id);
CREATE INDEX sticker_packs_by_scope ON sticker_packs (scope_type, space_id, creator_id);
CREATE UNIQUE INDEX sticker_packs_of_space ON sticker_packs (space_id) WHERE scope_type = 'space';

CREATE TABLE sticker_pack_versions (
  id TEXT PRIMARY KEY,
  pack_id TEXT NOT NULL REFERENCES sticker_packs (id) ON DELETE CASCADE,
  version INTEGER NOT NULL,
  name TEXT NOT NULL,
  description TEXT,
  cover_asset_id TEXT REFERENCES sticker_assets (id) ON DELETE SET NULL,
  status TEXT NOT NULL DEFAULT 'draft',
  review_notes TEXT,
  reviewed_by INTEGER REFERENCES users (id) ON DELETE SET NULL,
  reviewed_at INTEGER,
  created_at INTEGER NOT NULL,
  UNIQUE (pack_id, version)
) STRICT, WITHOUT ROWID;

CREATE TABLE sticker_pack_items (
  id TEXT PRIMARY KEY,
  pack_id TEXT NOT NULL REFERENCES sticker_packs (id) ON DELETE CASCADE,
  version_id TEXT NOT NULL REFERENCES sticker_pack_versions (id) ON DELETE CASCADE,
  asset_id TEXT NOT NULL REFERENCES sticker_assets (id) ON DELETE RESTRICT,
  name TEXT NOT NULL,
  sort_order INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'active',
  created_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX sticker_pack_items_by_pack ON sticker_pack_items (pack_id);
CREATE INDEX sticker_pack_items_by_version ON sticker_pack_items (version_id);
CREATE INDEX sticker_pack_items_by_asset ON sticker_pack_items (asset_id);

CREATE TABLE user_installed_packs (
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  pack_id TEXT NOT NULL REFERENCES sticker_packs (id) ON DELETE CASCADE,
  installed_at INTEGER NOT NULL,
  PRIMARY KEY (user_id, pack_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX user_installed_packs_by_pack ON user_installed_packs (pack_id);

-- Games

CREATE TABLE game_icon_assets (
  id TEXT PRIMARY KEY,
  created_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE game_icons (
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  icon_id TEXT NOT NULL REFERENCES game_icon_assets (id),
  created_at INTEGER NOT NULL,
  PRIMARY KEY (user_id, icon_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX game_icons_by_asset ON game_icons (icon_id);

CREATE TABLE installed_games (
  id TEXT PRIMARY KEY,
  manifest_url TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  version TEXT NOT NULL,
  previous_version TEXT,
  description TEXT NOT NULL DEFAULT '',
  author TEXT NOT NULL DEFAULT '',
  license TEXT NOT NULL DEFAULT '',
  homepage TEXT,
  min_players INTEGER NOT NULL DEFAULT 1,
  max_players INTEGER NOT NULL DEFAULT 16,
  icon_path TEXT,
  cover_path TEXT,
  capabilities_json TEXT NOT NULL DEFAULT '{}',
  approved_permissions_json TEXT,
  -- What the game can do without. NULL if it does not say so.
  optional_permissions_json TEXT,
  -- What an admin decided about those: names with true or false.
  permission_decisions_json TEXT NOT NULL DEFAULT '{}',
  pending_update_json TEXT,
  bundle_sha256 TEXT NOT NULL DEFAULT '',
  signing_key TEXT,
  auto_update INTEGER NOT NULL DEFAULT 1,
  enabled_by_default INTEGER NOT NULL DEFAULT 1,
  disabled INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'installing',
  last_error TEXT,
  manifest_etag TEXT,
  installed_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  last_checked_at INTEGER
) STRICT, WITHOUT ROWID;

CREATE TABLE space_enabled_games (
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  game_id TEXT NOT NULL REFERENCES installed_games (id) ON DELETE CASCADE,
  enabled INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (space_id, game_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX space_enabled_games_by_game ON space_enabled_games (game_id);

CREATE TABLE game_player_stats (
  game_id TEXT NOT NULL,
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  total_xp INTEGER NOT NULL DEFAULT 0 CHECK (total_xp >= 0),
  wins INTEGER NOT NULL DEFAULT 0 CHECK (wins >= 0),
  completed_rounds INTEGER NOT NULL DEFAULT 0 CHECK (completed_rounds >= wins),
  PRIMARY KEY (game_id, space_id, user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX game_player_stats_ranking ON game_player_stats (game_id, space_id, total_xp, wins, user_id);
CREATE INDEX game_player_stats_by_user ON game_player_stats (user_id);
CREATE INDEX game_player_stats_by_space ON game_player_stats (space_id);

CREATE TABLE game_round_results (
  game_id TEXT NOT NULL,
  round_id TEXT NOT NULL,
  space_id INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
  channel_id INTEGER REFERENCES channels (id) ON DELETE SET NULL,
  finished_at INTEGER NOT NULL,
  scoring_version INTEGER NOT NULL,
  PRIMARY KEY (game_id, round_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX game_round_results_by_space ON game_round_results (space_id, game_id);
CREATE INDEX game_round_results_by_channel ON game_round_results (channel_id) WHERE channel_id IS NOT NULL;

CREATE TABLE game_round_participants (
  game_id TEXT NOT NULL,
  round_id TEXT NOT NULL,
  user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  place INTEGER CHECK (place >= 1),
  team INTEGER,
  score INTEGER,
  xp INTEGER NOT NULL CHECK (xp >= 0),
  outcome TEXT NOT NULL,
  PRIMARY KEY (game_id, round_id, user_id),
  FOREIGN KEY (game_id, round_id) REFERENCES game_round_results (game_id, round_id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX game_round_participants_by_user ON game_round_participants (user_id);

-- The instance

CREATE TABLE invite_links (
  id INTEGER PRIMARY KEY,
  token TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  created_by INTEGER NOT NULL REFERENCES users (id),
  max_uses INTEGER,
  used_count INTEGER NOT NULL DEFAULT 0,
  expires_at INTEGER,
  revoked_at INTEGER,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX invite_links_by_age ON invite_links (created_at);

CREATE TABLE invite_redemptions (
  id INTEGER PRIMARY KEY,
  invite_id INTEGER NOT NULL REFERENCES invite_links (id) ON DELETE CASCADE,
  user_id INTEGER REFERENCES users (id) ON DELETE SET NULL,
  registrant_username TEXT NOT NULL,
  redeemed_at INTEGER NOT NULL
) STRICT;
CREATE INDEX invite_redemptions_by_invite ON invite_redemptions (invite_id);
CREATE INDEX invite_redemptions_by_user ON invite_redemptions (user_id);

CREATE TABLE instance_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  instance_name TEXT NOT NULL DEFAULT 'Veyvox',
  worker_id INTEGER NOT NULL CHECK (worker_id BETWEEN 0 AND 1023),
  registration_open INTEGER,
  space_creation_open INTEGER NOT NULL DEFAULT 1,
  max_bitrate_kbps INTEGER NOT NULL DEFAULT 20000,
  min_bitrate_kbps INTEGER NOT NULL DEFAULT 500,
  bitrate_step_kbps INTEGER NOT NULL DEFAULT 500,
  allowed_resolutions TEXT NOT NULL DEFAULT '540,720,1080',
  allowed_framerates TEXT NOT NULL DEFAULT '30,45,60',
  max_resolution INTEGER NOT NULL DEFAULT 1080,
  max_framerate INTEGER NOT NULL DEFAULT 60,
  bitrate_matrix_overrides TEXT,
  allow_custom_bitrate INTEGER NOT NULL DEFAULT 1,
  camera_mode TEXT NOT NULL DEFAULT 'fixed',
  camera_default_resolution INTEGER NOT NULL DEFAULT 720,
  camera_default_framerate INTEGER NOT NULL DEFAULT 30,
  camera_default_bitrate_kbps INTEGER NOT NULL DEFAULT 2000,
  camera_allowed_resolutions TEXT NOT NULL DEFAULT '540,720,1080',
  camera_allowed_framerates TEXT NOT NULL DEFAULT '30,60',
  camera_min_bitrate_kbps INTEGER NOT NULL DEFAULT 300,
  camera_max_bitrate_kbps INTEGER NOT NULL DEFAULT 4000,
  camera_allow_custom_bitrate INTEGER NOT NULL DEFAULT 1,
  max_upload_size_bytes INTEGER,
  max_sticker_size_bytes INTEGER,
  disk_cleanup_enabled INTEGER NOT NULL DEFAULT 0,
  disk_cleanup_threshold_percent INTEGER NOT NULL DEFAULT 90,
  disk_cleanup_target_percent INTEGER NOT NULL DEFAULT 80,
  disk_cleanup_min_age_days INTEGER NOT NULL DEFAULT 30,
  default_games_seeded INTEGER NOT NULL DEFAULT 0,
  gif_api_key TEXT,
  giphy_api_key TEXT,
  push_vapid_public_key TEXT,
  push_vapid_private_key TEXT,
  installed_at INTEGER,
  updated_at INTEGER NOT NULL
) STRICT;
