import { sqliteTable, text, integer, primaryKey, foreignKey, real, index, uniqueIndex, check } from 'drizzle-orm/sqlite-core';
import { sql } from 'drizzle-orm';
import type { Embed } from '@veyvox/shared';

export const users = sqliteTable('users', {
  id: text('id').primaryKey(),
  username: text('username').unique().notNull(),
  displayName: text('display_name'),
  passwordHash: text('password_hash').notNull(),
  avatar: text('avatar'),
  /** Live presence: the chosen status while connected, 'offline' with no connection. */
  status: text('status').default('offline'),
  /**
   * The status the user picked ('online' | 'idle' | 'dnd'). Survives disconnects
   * and restarts; published as `status` when a connection authenticates.
   */
  chosenStatus: text('chosen_status').notNull().default('online'),
  customStatus: text('custom_status'),
  isAdmin: integer('is_admin').default(0),
  banner: text('banner'),
  accentColor: text('accent_color'),
  avatarColor: text('avatar_color'),
  bio: text('bio'),
  isDeleted: integer('is_deleted').default(0),
  discoverable: integer('discoverable').default(1),
  profileUpdatedAt: integer('profile_updated_at'),
  passwordChangedAt: integer('password_changed_at'),
  showActivity: integer('show_activity').notNull().default(1),
  /** 1 = the account turned Developer Mode on: shows the Bots tab in its settings. Self-view only. */
  developerMode: integer('developer_mode').notNull().default(0),
  /** 1 = bot account: no password login, authenticates with an owner-issued token. */
  isBot: integer('is_bot').notNull().default(0),
  /** users.id of the human who created the bot. No FK: tombstoneUser keeps the row. */
  botOwnerId: text('bot_owner_id'),
  /**
   * A bot's stored status, JSON `{ type, name }` (`BotActivity`), or null. Set
   * by the owner. Applied as
   * the bot's live activity when it connects (ws/botActivity.ts).
   */
  botActivity: text('bot_activity'),
  /**
   * A bot's requested space permissions: a permission bitmask as a canonical
   * decimal string, null or '0' for none. Set by the owner. A manager
   * adding the bot to a space grants any subset of it through the bot's
   * managed role (`roles.managed_bot_id`).
   */
  botRequestedPermissions: text('bot_requested_permissions'),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  botOwnerIdx: index('idx_users_bot_owner_id').on(table.botOwnerId),
}));

export const spaces = sqliteTable('spaces', {
  id: text('id').primaryKey(),
  name: text('name').notNull(),
  icon: text('icon'),
  banner: text('banner'),
  avatarColor: text('avatar_color'),
  ownerId: text('owner_id').notNull().references(() => users.id),
  ownerTitle: text('owner_title'),
  // Owner display (OwnerDisplay in shared/src/types.ts), set by the owner
  // alone and reset to these defaults on an ownership transfer.
  ownerHoisted: integer('owner_hoisted').notNull().default(1),
  ownerColor: text('owner_color'),
  ownerColorOverride: integer('owner_color_override').notNull().default(0),
  ownerCrown: integer('owner_crown').notNull().default(0),
  ownerMentionable: integer('owner_mentionable').notNull().default(0),
  inviteCode: text('invite_code').unique(),
  visibility: text('visibility').default('private'),
  description: text('description'),
  afkChannelId: text('afk_channel_id'),
  afkTimeoutSeconds: integer('afk_timeout_seconds').notNull().default(300),
  createdAt: integer('created_at').notNull(),
});

export const soundboardSettings = sqliteTable('soundboard_settings', {
  spaceId: text('space_id').primaryKey().references(() => spaces.id, { onDelete: 'cascade' }),
  enabled: integer('enabled', { mode: 'boolean' }).notNull().default(true),
  allowMemberUploads: integer('allow_member_uploads', { mode: 'boolean' }).notNull().default(true),
  maxDurationSeconds: real('max_duration_seconds').notNull().default(30),
  maxSounds: integer('max_sounds').notNull().default(100),
});

export const soundboardSounds = sqliteTable('soundboard_sounds', {
  id: text('id').primaryKey(),
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  uploaderId: text('uploader_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  name: text('name').notNull(),
  emoji: text('emoji').notNull(),
  filename: text('filename').notNull(),
  durationSeconds: real('duration_seconds').notNull(),
  createdAt: integer('created_at').notNull(),
}, table => ({ spaceIdx: index('idx_soundboard_sounds_space_id').on(table.spaceId) }));

export const spaceMembers = sqliteTable('space_members', {
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  nickname: text('nickname'),
  joinedAt: integer('joined_at').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.spaceId, table.userId] }),
  userIdx: index('idx_space_members_user_id').on(table.userId),
}));

export const channelCategories = sqliteTable('channel_categories', {
  id: text('id').primaryKey(),
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  name: text('name').notNull(),
  position: integer('position').default(0),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  spaceIdx: index('idx_channel_categories_space_id').on(table.spaceId),
}));

export const channels = sqliteTable('channels', {
  id: text('id').primaryKey(),
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  name: text('name').notNull(),
  type: text('type').notNull(),
  topic: text('topic'),
  position: integer('position').default(0),
  categoryId: text('category_id'),
  /** Voice channels only: ceiling of each member's microphone Opus bitrate, in kbps. */
  voiceBitrateKbps: integer('voice_bitrate_kbps').notNull().default(128),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  spaceIdx: index('idx_channels_space_id').on(table.spaceId),
}));

export const installedGames = sqliteTable('installed_games', {
  id: text('id').primaryKey(),
  manifestUrl: text('manifest_url').notNull().unique(),
  name: text('name').notNull(),
  version: text('version').notNull(),
  description: text('description').notNull().default(''),
  author: text('author').notNull().default(''),
  license: text('license').notNull().default(''),
  homepage: text('homepage'),
  minPlayers: integer('min_players').notNull().default(1),
  maxPlayers: integer('max_players').notNull().default(16),
  iconPath: text('icon_path'),
  coverPath: text('cover_path'),
  capabilitiesJson: text('capabilities_json').notNull().default('{}'),
  bundleSha256: text('bundle_sha256').notNull().default(''),
  autoUpdate: integer('auto_update').notNull().default(1),
  enabledByDefault: integer('enabled_by_default').notNull().default(1),
  status: text('status', { enum: ['installed', 'installing', 'error'] }).notNull().default('installing'),
  lastError: text('last_error'),
  manifestEtag: text('manifest_etag'),
  installedAt: integer('installed_at').notNull(),
  updatedAt: integer('updated_at').notNull(),
  lastCheckedAt: integer('last_checked_at'),
  /** Turned off for the whole instance by an admin; its code does not run. */
  disabled: integer('disabled').notNull().default(0),
  /** The version kept on disk that a rollback returns to. */
  previousVersion: text('previous_version'),
  /** JSON array of approved plugin permissions; null = installed before permissions existed (all of them). */
  approvedPermissionsJson: text('approved_permissions_json'),
  /** JSON `{version, permissions}` of an update waiting for approval of new permissions. */
  pendingUpdateJson: text('pending_update_json'),
  /** Ed25519 public key (base64) of the first signed version; later versions must match it. */
  signingKey: text('signing_key'),
});

export const spaceEnabledGames = sqliteTable('space_enabled_games', {
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  gameId: text('game_id').notNull().references(() => installedGames.id, { onDelete: 'cascade' }),
  enabled: integer('enabled').notNull(),
  updatedAt: integer('updated_at').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.spaceId, table.gameId] }),
  gameIdx: index('idx_space_enabled_games_game').on(table.gameId),
}));

export const gameRoundResults = sqliteTable('game_round_results', {
  gameId: text('game_id').notNull(),
  roundId: text('round_id').notNull(),
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  channelId: text('channel_id').references(() => channels.id, { onDelete: 'set null' }),
  finishedAt: integer('finished_at').notNull(),
  scoringVersion: integer('scoring_version').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.gameId, table.roundId] }),
  gameSpaceIdx: index('idx_game_results_game_space').on(table.gameId, table.spaceId),
}));

export const gameRoundParticipants = sqliteTable('game_round_participants', {
  gameId: text('game_id').notNull(),
  roundId: text('round_id').notNull(),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  place: integer('place'),
  team: integer('team'),
  score: integer('score'),
  xp: integer('xp').notNull(),
  outcome: text('outcome', { enum: ['completed', 'abandoned', 'unranked'] }).notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.gameId, table.roundId, table.userId] }),
  roundFk: foreignKey({
    columns: [table.gameId, table.roundId],
    foreignColumns: [gameRoundResults.gameId, gameRoundResults.roundId],
  }).onDelete('cascade'),
  userIdx: index('idx_game_participants_user').on(table.userId),
  validValues: check('game_participant_valid', sql`${table.xp} >= 0 AND (${table.place} IS NULL OR ${table.place} >= 1)`),
}));

export const gamePlayerStats = sqliteTable('game_player_stats', {
  gameId: text('game_id').notNull(),
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  totalXp: integer('total_xp').notNull().default(0),
  wins: integer('wins').notNull().default(0),
  completedRounds: integer('completed_rounds').notNull().default(0),
}, (table) => ({
  pk: primaryKey({ columns: [table.gameId, table.spaceId, table.userId] }),
  rankIdx: index('idx_game_stats_ranking').on(table.gameId, table.spaceId, table.totalXp, table.wins, table.userId),
  userIdx: index('idx_game_stats_user').on(table.userId),
  nonnegative: check('game_stats_nonnegative', sql`${table.totalXp} >= 0 AND ${table.wins} >= 0 AND ${table.completedRounds} >= ${table.wins}`),
}));

export const messages = sqliteTable('messages', {
  id: text('id').primaryKey(),
  channelId: text('channel_id').notNull().references(() => channels.id, { onDelete: 'cascade' }),
  /** The member who wrote it (for a system row, who caused it). Null for a webhook's message, whose author is its `webhook_messages` row. */
  userId: text('user_id').references(() => users.id),
  replyToId: text('reply_to_id'),
  content: text('content'),
  type: text('type', { enum: ['user', 'system'] }).notNull().default('user'),
  editedAt: integer('edited_at'),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  replyToFk: foreignKey({
    columns: [table.replyToId],
    foreignColumns: [table.id],
  }).onDelete('set null'),
  // History pages (utils/messagePaging.ts): newest first within a channel, so
  // opening a channel reads one page instead of sorting every message in it.
  historyIdx: index('idx_messages_channel_history').on(table.channelId, table.createdAt, table.id),
  userIdx: index('idx_messages_user_id').on(table.userId),
  // Unread counts (ws/channelUnreadCounts.ts): the messages of a channel after
  // a read cursor, compared as numbers, with the author to leave out the
  // reader's own and the type to leave out system rows, so a count reads the
  // index alone. The expression is unqualified because SQLite refuses a
  // qualified column in an index expression, and the query must spell it
  // `CAST(... AS INTEGER)` in this case for the planner to match it.
  unreadIdx: index('idx_messages_channel_unread').on(table.channelId, sql`CAST(id AS INTEGER)`, table.userId, table.type),
  // Unread mentions (ws/channelUnreadCounts.ts): only the messages that can
  // hold a mention token, each of which has an '@'. A query must repeat the
  // condition as written here for the planner to use the index.
  mentionIdx: index('idx_messages_channel_mentions').on(table.channelId, sql`CAST(id AS INTEGER)`)
    .where(sql`instr(content, '@') > 0`),
}));

/** Incoming webhooks of text channels (docs/systems/webhooks.md). */
export const webhooks = sqliteTable('webhooks', {
  id: text('id').primaryKey(),
  channelId: text('channel_id').notNull().references(() => channels.id, { onDelete: 'cascade' }),
  /** Who issued the current token. Every delivery needs their permissions in the channel. */
  issuerId: text('issuer_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  name: text('name').notNull(),
  /** Bare upload filename. */
  avatar: text('avatar'),
  /** SHA-256 of the token, hex. The token itself is shown once and never stored. */
  tokenHash: text('token_hash').notNull(),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  channelIdx: index('idx_webhooks_channel_id').on(table.channelId),
}));

/**
 * What a webhook's message showed when it was sent: its author and its cards.
 * A copy, so renaming or deleting the webhook does not rewrite history; hence
 * no foreign key to `webhooks`.
 */
export const webhookMessages = sqliteTable('webhook_messages', {
  messageId: text('message_id').primaryKey().references(() => messages.id, { onDelete: 'cascade' }),
  webhookId: text('webhook_id').notNull(),
  /** The webhook's own name; `name` is the one this message was sent under. */
  webhookName: text('webhook_name').notNull(),
  name: text('name').notNull(),
  /** Bare upload filename (the webhook's own avatar) or the http(s) URL the sender gave. */
  avatar: text('avatar'),
  /** The role mentions that alert, decided on delivery (utils/massMentionGate.ts). */
  mentionRoleIds: text('mention_role_ids', { mode: 'json' }).$type<string[]>().notNull(),
  embeds: text('embeds', { mode: 'json' }).$type<Embed[]>().notNull(),
});

export const pinnedMessages = sqliteTable('pinned_messages', {
  id: text('id').primaryKey(),
  channelId: text('channel_id').notNull().references(() => channels.id, { onDelete: 'cascade' }),
  messageId: text('message_id').notNull().references(() => messages.id, { onDelete: 'cascade' }),
  pinnedById: text('pinned_by_id'),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  channelIdx: index('idx_pinned_messages_channel').on(table.channelId),
  messageUnique: uniqueIndex('idx_pinned_messages_message').on(table.messageId),
}));

/**
 * The sends clients named (`clientId`), each with the message it created, so a
 * repeated request answers with that message (utils/messageSendKeys.ts).
 * `channel_id` and `message_id` name a space or a DM message and carry no
 * foreign key: the row outlives a deleted message, which a repeat must not
 * bring back. The storage janitor drops rows after 7 days.
 */
export const messageSendKeys = sqliteTable('message_send_keys', {
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  clientId: text('client_id').notNull(),
  channelId: text('channel_id').notNull(),
  messageId: text('message_id').notNull(),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.userId, table.clientId] }),
}));

/** The pins of DMs and group DMs; `pinned_messages` with DM foreign keys. */
export const dmPinnedMessages = sqliteTable('dm_pinned_messages', {
  id: text('id').primaryKey(),
  dmChannelId: text('dm_channel_id').notNull().references(() => dmChannels.id, { onDelete: 'cascade' }),
  messageId: text('message_id').notNull().references(() => dmMessages.id, { onDelete: 'cascade' }),
  pinnedById: text('pinned_by_id'),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  channelIdx: index('idx_dm_pinned_messages_channel').on(table.dmChannelId),
  messageUnique: uniqueIndex('idx_dm_pinned_messages_message').on(table.messageId),
}));

/**
 * Which `dm_messages` rows are the "X pinned a message" kind. Those rows are
 * passive: not unread, not the conversation's preview. They are listed here so
 * the unread count can leave them out and still read its index alone
 * (ws/channelUnreadCounts.ts) instead of the content of every message.
 */
export const dmPinNotices = sqliteTable('dm_pin_notices', {
  messageId: text('message_id').primaryKey().references(() => dmMessages.id, { onDelete: 'cascade' }),
});

/**
 * How far a user has seen the pins of a text channel or a DM: the creation
 * time of the newest pin their pins panel showed. Exactly one of the two ids
 * is set. No row: they never opened that panel.
 */
export const pinReadStates = sqliteTable('pin_read_states', {
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  channelId: text('channel_id').references(() => channels.id, { onDelete: 'cascade' }),
  dmChannelId: text('dm_channel_id').references(() => dmChannels.id, { onDelete: 'cascade' }),
  seenAt: integer('seen_at').notNull(),
}, (table) => ({
  channelUserUnique: uniqueIndex('idx_pin_read_states_channel_user').on(table.channelId, table.userId),
  dmChannelUserUnique: uniqueIndex('idx_pin_read_states_dm_channel_user').on(table.dmChannelId, table.userId),
  oneTarget: check('pin_read_state_target', sql`(${table.channelId} IS NULL) <> (${table.dmChannelId} IS NULL)`),
}));

export const attachments = sqliteTable('attachments', {
  id: text('id').primaryKey(),
  messageId: text('message_id').references(() => messages.id, { onDelete: 'cascade' }),
  dmMessageId: text('dm_message_id').references(() => dmMessages.id, { onDelete: 'cascade' }),
  uploaderId: text('uploader_id'),
  filename: text('filename').notNull(),
  originalName: text('original_name').notNull(),
  mimetype: text('mimetype').notNull(),
  size: integer('size').notNull(),
  thumbnailFilename: text('thumbnail_filename'),
  width: integer('width'),
  height: integer('height'),
  duration: real('duration'),
  // Tri-state web-playability for video attachments: 1 = decodable in a
  // browser <video>, 0 = known-undecodable (e.g. HEVC .mov), NULL = unknown
  // (codec unprobed / non-video). Drives the client's download fallback.
  playable: integer('playable', { mode: 'boolean' }),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  messageIdx: index('idx_attachments_message_id').on(table.messageId),
  dmMessageIdx: index('idx_attachments_dm_message_id').on(table.dmMessageId),
}));

export const embeds = sqliteTable('embeds', {
  id: text('id').primaryKey(),
  messageId: text('message_id').references(() => messages.id, { onDelete: 'cascade' }),
  dmMessageId: text('dm_message_id').references(() => dmMessages.id, { onDelete: 'cascade' }),
  url: text('url').notNull(),
  embedType: text('embed_type').notNull(),
  provider: text('provider'),
  title: text('title'),
  description: text('description'),
  image: text('image'),
  embedUrl: text('embed_url'),
  width: integer('width'),
  height: integer('height'),
  color: text('color'),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  messageIdx: index('idx_embeds_message_id').on(table.messageId),
  dmMessageIdx: index('idx_embeds_dm_message_id').on(table.dmMessageId),
}));

export const dmChannels = sqliteTable('dm_channels', {
  id: text('id').primaryKey(),
  ownerId: text('owner_id'),
  /** Private uniqueness key for the two local participants; never serialized. */
  pairKey: text('pair_key'),
  deletedAt: integer('deleted_at'),
  createdAt: integer('created_at').notNull(),
  name: text('name'),
  icon: text('icon'),
  metadataUpdatedAt: integer('metadata_updated_at').default(0).notNull(),
}, (table) => ({
  pairIdx: uniqueIndex('idx_dm_pair_key')
    .on(table.pairKey)
    .where(sql`pair_key IS NOT NULL`),
}));

export const dmMembers = sqliteTable('dm_members', {
  dmChannelId: text('dm_channel_id').notNull().references(() => dmChannels.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  closed: integer('closed').default(0),
}, (table) => ({
  pk: primaryKey({ columns: [table.dmChannelId, table.userId] }),
  userIdx: index('idx_dm_members_user_id').on(table.userId),
}));

export const dmMessages = sqliteTable('dm_messages', {
  id: text('id').primaryKey(),
  dmChannelId: text('dm_channel_id').notNull().references(() => dmChannels.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id),
  replyToId: text('reply_to_id'),
  content: text('content'),
  type: text('type').notNull().default('user'),
  editedAt: integer('edited_at'),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  replyToFk: foreignKey({
    columns: [table.replyToId],
    foreignColumns: [table.id],
  }).onDelete('set null'),
  // History pages, as idx_messages_channel_history above.
  historyIdx: index('idx_dm_messages_channel_history').on(table.dmChannelId, table.createdAt, table.id),
  userIdx: index('idx_dm_messages_user_id').on(table.userId),
  // Unread counts, as idx_messages_channel_unread above.
  unreadIdx: index('idx_dm_messages_channel_unread').on(table.dmChannelId, sql`CAST(id AS INTEGER)`, table.userId),
}));

export const friends = sqliteTable('friends', {
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  friendId: text('friend_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.userId, table.friendId] }),
  userIdx: index('idx_friends_user_id').on(table.userId),
  friendIdx: index('idx_friends_friend_id').on(table.friendId),
}));

export const friendRequests = sqliteTable('friend_requests', {
  id: text('id').primaryKey(),
  fromId: text('from_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  toId: text('to_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  status: text('status').default('pending'), // 'pending', 'accepted', 'declined'
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  toIdx: index('idx_friend_requests_to_id').on(table.toId),
  fromIdx: index('idx_friend_requests_from_id').on(table.fromId),
}));

export const reactions = sqliteTable('reactions', {
  id: text('id').primaryKey(),
  messageId: text('message_id').notNull().references(() => messages.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  emoji: text('emoji').notNull(),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  messageIdx: index('idx_reactions_message_id').on(table.messageId),
  // One reaction per user, emoji and message. A repeat insert is refused.
  messageUserEmojiIdx: uniqueIndex('idx_reactions_message_user_emoji').on(table.messageId, table.userId, table.emoji),
}));

export const dmReactions = sqliteTable('dm_reactions', {
  id: text('id').primaryKey(),
  dmMessageId: text('dm_message_id').notNull().references(() => dmMessages.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  emoji: text('emoji').notNull(),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  dmMessageIdx: index('idx_dm_reactions_dm_message_id').on(table.dmMessageId),
  // One reaction per user, emoji and message. A repeat insert is refused.
  dmMessageUserEmojiIdx: uniqueIndex('idx_dm_reactions_message_user_emoji').on(table.dmMessageId, table.userId, table.emoji),
}));

export const roles = sqliteTable('roles', {
  id: text('id').primaryKey(),
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  name: text('name').notNull(),
  color: text('color').default('#b9bbbe'),
  position: integer('position').default(0),
  permissions: text('permissions'), // JSON string of permission keys
  // Any member may mention the role; otherwise only MENTION_EVERYONE holders.
  mentionable: integer('mentionable').notNull().default(0),
  // Its holders get their own group in the member list. The column default
  // keeps the roles that existed before the setting shown; a role created
  // through the API starts hidden (POST /api/spaces/:id/roles writes 0).
  hoisted: integer('hoisted').notNull().default(1),
  createdAt: integer('created_at').notNull(),
  /**
   * Set on a bot's managed role: the bot (users.id) the role was created for
   * when it was added to the space. Only that bot holds it; it cannot be
   * deleted or given to anyone else, and it goes when the bot leaves the
   * space (utils/botRoles.ts). No FK: tombstoneUser keeps the user row.
   */
  managedBotId: text('managed_bot_id'),
}, (table) => ({
  spaceIdx: index('idx_roles_space_id').on(table.spaceId),
  managedBotIdx: uniqueIndex('idx_roles_managed_bot').on(table.spaceId, table.managedBotId),
}));

export const memberRoles = sqliteTable('member_roles', {
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  roleId: text('role_id').notNull().references(() => roles.id, { onDelete: 'cascade' }),
}, (table) => ({
  pk: primaryKey({ columns: [table.spaceId, table.userId, table.roleId] }),
  userSpaceIdx: index('idx_member_roles_user_id_space_id').on(table.userId, table.spaceId),
}));

export const channelOverrides = sqliteTable('channel_overrides', {
  channelId: text('channel_id').notNull().references(() => channels.id, { onDelete: 'cascade' }),
  targetType: text('target_type').notNull(), // 'role' | 'member'
  targetId: text('target_id').notNull(), // role ID or user ID
  allow: text('allow').notNull().default('0'), // BigInt decimal string
  deny: text('deny').notNull().default('0'), // BigInt decimal string
}, (table) => ({
  pk: primaryKey({ columns: [table.channelId, table.targetType, table.targetId] }),
  channelIdx: index('idx_channel_overrides_channel_id').on(table.channelId),
}));

export const categoryOverrides = sqliteTable('category_overrides', {
  categoryId: text('category_id').notNull().references(() => channelCategories.id, { onDelete: 'cascade' }),
  targetType: text('target_type').notNull(),
  targetId: text('target_id').notNull(),
  allow: text('allow').notNull().default('0'),
  deny: text('deny').notNull().default('0'),
}, (table) => ({
  pk: primaryKey({ columns: [table.categoryId, table.targetType, table.targetId] }),
  categoryIdx: index('idx_category_overrides_category_id').on(table.categoryId),
}));

export const readStates = sqliteTable('read_states', {
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  channelId: text('channel_id').notNull(),
  lastReadMessageId: text('last_read_message_id').notNull(),
  updatedAt: integer('updated_at').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.userId, table.channelId] }),
  userIdx: index('idx_read_states_user_id').on(table.userId),
}));

/**
 * A user's notification setting for a space (`channel_id` NULL) or for one
 * channel of it. Keyed by the user's local row. `level` NULL is "not chosen": the channel inherits the space,
 * the space uses the default. `muted` with `muted_until` NULL lasts until
 * lifted. A row with no choice left is deleted, not kept.
 * See docs/systems/sounds.md ("Notification settings").
 */
export const notificationSettings = sqliteTable('notification_settings', {
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  channelId: text('channel_id').references(() => channels.id, { onDelete: 'cascade' }),
  level: text('level'),
  muted: integer('muted').notNull().default(0),
  mutedUntil: integer('muted_until'),
  suppressEveryone: integer('suppress_everyone').notNull().default(0),
  suppressRoles: integer('suppress_roles').notNull().default(0),
  updatedAt: integer('updated_at').notNull(),
}, (table) => ({
  // One space-wide row and one row per channel, per user. Two partial
  // indexes because a NULL channel_id never collides in a plain unique index.
  spaceRowIdx: uniqueIndex('idx_notification_settings_space_row')
    .on(table.userId, table.spaceId)
    .where(sql`${table.channelId} IS NULL`),
  channelRowIdx: uniqueIndex('idx_notification_settings_channel_row')
    .on(table.userId, table.channelId)
    .where(sql`${table.channelId} IS NOT NULL`),
}));

export const spaceFolders = sqliteTable('space_folders', {
  id: text('id').primaryKey(),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  name: text('name'),
  color: text('color'),
  position: integer('position').default(0),
  createdAt: integer('created_at').notNull(),
});

export const spaceFolderMembers = sqliteTable('space_folder_members', {
  folderId: text('folder_id').notNull().references(() => spaceFolders.id, { onDelete: 'cascade' }),
  spaceId: text('space_id').notNull(),
  position: integer('position').default(0),
}, (table) => ({
  pk: primaryKey({ columns: [table.folderId, table.spaceId] }),
}));

export const userSpaceLayout = sqliteTable('user_space_layout', {
  userId: text('user_id').primaryKey().references(() => users.id, { onDelete: 'cascade' }),
  layout: text('layout').notNull().default('[]'),
  updatedAt: integer('updated_at').notNull(),
});

/**
 * The direct conversations a user keeps in the space sidebar (dm-system.md,
 * "Conversations in the sidebar"), in the order they were added. Not to be
 * confused with messages pinned inside a conversation.
 */
export const sidebarDms = sqliteTable('sidebar_dms', {
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  dmChannelId: text('dm_channel_id').notNull().references(() => dmChannels.id, { onDelete: 'cascade' }),
  position: integer('position').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.userId, table.dmChannelId] }),
  dmChannelIdx: index('idx_sidebar_dms_dm_channel_id').on(table.dmChannelId),
}));

/**
 * A browser's Web Push subscription (push.md). One row per push endpoint: a
 * browser that signs in as someone else moves the row to them. It ends with
 * the session that registered it, and when the push service reports it gone.
 */
export const pushSubscriptions = sqliteTable('push_subscriptions', {
  endpoint: text('endpoint').primaryKey(),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  p256dh: text('p256dh').notNull(),
  auth: text('auth').notNull(),
  createdAt: integer('created_at').notNull(),
  /** When the client last registered it; past the per-account limit the oldest goes first. */
  registeredAt: integer('registered_at').notNull(),
  /** When the session that registered it ends (ms). Nothing is pushed after that. */
  expiresAt: integer('expires_at').notNull(),
}, (table) => ({
  userIdx: index('idx_push_subscriptions_user_id').on(table.userId),
}));

export const instanceSettings = sqliteTable('instance_settings', {
  id: integer('id').primaryKey().default(1),
  instanceName: text('instance_name').default('Backspace'),
  workerId: integer('worker_id'),
  maxBitrateKbps: integer('max_bitrate_kbps').notNull().default(20000),
  minBitrateKbps: integer('min_bitrate_kbps').notNull().default(500),
  bitrateStepKbps: integer('bitrate_step_kbps').notNull().default(500),
  allowedResolutions: text('allowed_resolutions').notNull().default('540,720,1080'),
  allowedFramerates: text('allowed_framerates').notNull().default('30,45,60'),
  maxResolution: integer('max_resolution').notNull().default(1080),
  maxFramerate: integer('max_framerate').notNull().default(60),
  registrationOpen: integer('registration_open'),  // null = use env var default, 0/1 = explicit
  spaceCreationOpen: integer('space_creation_open').notNull().default(1),
  /** Klipy API key. Stays on the server. */
  gifApiKey: text('gif_api_key'),
  /** GIPHY API key. Sent to signed-in members, whose clients call GIPHY directly. */
  giphyApiKey: text('giphy_api_key'),
  bitrateMatrixOverrides: text('bitrate_matrix_overrides'),
  allowCustomBitrate: integer('allow_custom_bitrate').notNull().default(1),
  /** The instance's camera policy: fixed admin defaults or member choice within bounds. */
  cameraMode: text('camera_mode').notNull().default('fixed'),
  cameraDefaultResolution: integer('camera_default_resolution').notNull().default(720),
  cameraDefaultFramerate: integer('camera_default_framerate').notNull().default(30),
  cameraDefaultBitrateKbps: integer('camera_default_bitrate_kbps').notNull().default(2000),
  cameraAllowedResolutions: text('camera_allowed_resolutions').notNull().default('540,720,1080'),
  cameraAllowedFramerates: text('camera_allowed_framerates').notNull().default('30,60'),
  cameraMinBitrateKbps: integer('camera_min_bitrate_kbps').notNull().default(300),
  cameraMaxBitrateKbps: integer('camera_max_bitrate_kbps').notNull().default(4000),
  cameraAllowCustomBitrate: integer('camera_allow_custom_bitrate').notNull().default(1),
  maxUploadSizeBytes: integer('max_upload_size_bytes'),
  maxStickerSizeBytes: integer('max_sticker_size_bytes'),
  diskCleanupEnabled: integer('disk_cleanup_enabled').notNull().default(0),
  diskCleanupThresholdPercent: integer('disk_cleanup_threshold_percent').notNull().default(90),
  diskCleanupTargetPercent: integer('disk_cleanup_target_percent').notNull().default(80),
  diskCleanupMinAgeDays: integer('disk_cleanup_min_age_days').notNull().default(30),
  /** 1 once the default game catalog (Juno) has been seeded; removing a default game does not re-seed it. */
  defaultGamesSeeded: integer('default_games_seeded').notNull().default(0),
  /** First-boot timestamp (ms); backfilled by ensureDefaults, so non-null after boot. */
  installedAt: integer('installed_at'),
  /** VAPID key pair (base64url) that signs Web Push (push.md), made when the first browser asks for it. The private key is never sent to a client. */
  pushVapidPublicKey: text('push_vapid_public_key'),
  pushVapidPrivateKey: text('push_vapid_private_key'),
  updatedAt: integer('updated_at').notNull(),
}, table => ({ singleton: check('instance_settings_singleton', sql`${table.id} = 1`) }));

export const bans = sqliteTable('bans', {
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  reason: text('reason'),
  bannedBy: text('banned_by').references(() => users.id),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.spaceId, table.userId] }),
  spaceIdx: index('idx_bans_space_id').on(table.spaceId),
}));

export const joinRequests = sqliteTable('join_requests', {
  id: text('id').primaryKey(),
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  message: text('message'),
  status: text('status').notNull().default('pending'),
  decidedBy: text('decided_by').references(() => users.id),
  createdAt: integer('created_at').notNull(),
  decidedAt: integer('decided_at'),
}, (table) => ({
  spaceStatusIdx: index('idx_join_requests_space_id_status').on(table.spaceId, table.status),
}));

export const voiceRestrictions = sqliteTable('voice_restrictions', {
  spaceId: text('space_id').notNull().references(() => spaces.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  restrictionType: text('restriction_type').notNull(), // 'mute' | 'deafen'
  moderatorId: text('moderator_id').references(() => users.id),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.spaceId, table.userId, table.restrictionType] }),
  spaceIdx: index('idx_voice_restrictions_space_id').on(table.spaceId),
}));

/**
 * A bot's access tokens: `bsb_<id>.<secret>`, shown once. Only the SHA-256 of
 * the secret is stored, so a copy of the database yields no usable token. A
 * bot holds up to MAX_BOT_TOKENS_PER_BOT, each revocable on its own; the
 * rows go with the bot (cascade on a real delete, explicit on a tombstone).
 */
export const botTokens = sqliteTable('bot_tokens', {
  /** The public half of the token (16 hex chars): the lookup key. */
  id: text('id').primaryKey(),
  botId: text('bot_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  tokenHash: text('token_hash').notNull(),
  name: text('name'),
  createdAt: integer('created_at').notNull(),
  /** Written at most once a minute per token. */
  lastUsedAt: integer('last_used_at'),
}, (table) => ({
  botIdx: index('idx_bot_tokens_bot_id').on(table.botId),
}));

/**
 * A moderator's mute or deafen of one bot SEAT (a `bot_voice_join` seat in one
 * voice channel). A bot sits in several channels at once, so its restrictions
 * are kept per channel; a person's stay per space in `voice_restrictions`.
 */
export const botSeatRestrictions = sqliteTable('bot_seat_restrictions', {
  channelId: text('channel_id').notNull().references(() => channels.id, { onDelete: 'cascade' }),
  botId: text('bot_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  restrictionType: text('restriction_type').notNull(), // 'mute' | 'deafen'
  moderatorId: text('moderator_id').references(() => users.id),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.channelId, table.botId, table.restrictionType] }),
  botIdx: index('idx_bot_seat_restrictions_bot_id').on(table.botId),
}));

export const inviteLinks = sqliteTable('invite_links', {
  id: text('id').primaryKey(),
  token: text('token').notNull().unique(),
  name: text('name').notNull(),
  createdBy: text('created_by').notNull().references(() => users.id),
  createdAt: integer('created_at').notNull(),
  maxUses: integer('max_uses'),
  usedCount: integer('used_count').notNull().default(0),
  expiresAt: integer('expires_at'),
  revokedAt: integer('revoked_at'),
}, (table) => ({
  createdAtIdx: index('idx_invite_links_created_at').on(table.createdAt),
}));

export const inviteRedemptions = sqliteTable('invite_redemptions', {
  id: text('id').primaryKey(),
  inviteId: text('invite_id').notNull().references(() => inviteLinks.id, { onDelete: 'cascade' }),
  userId: text('user_id').references(() => users.id, { onDelete: 'set null' }),
  registrantUsername: text('registrant_username').notNull(),
  redeemedAt: integer('redeemed_at').notNull(),
}, (table) => ({
  inviteIdx: index('idx_invite_redemptions_invite_id').on(table.inviteId),
  userIdx: index('idx_invite_redemptions_user_id').on(table.userId),
}));

/** Slash commands a bot registers for itself (replace-all through PUT /api/bots/@me/commands). */
export const botCommands = sqliteTable('bot_commands', {
  id: text('id').primaryKey(),
  botId: text('bot_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  name: text('name').notNull(),
  description: text('description').notNull(),
  /** JSON array of BotCommandOption. */
  options: text('options').notNull().default('[]'),
  updatedAt: integer('updated_at').notNull(),
  /**
   * Permissions a person needs in the invoking channel to see and use the
   * command (canonical decimal mask); null for none. Its subcommands and
   * groups may add their own, in `options`.
   */
  requiredPermissions: text('required_permissions'),
}, (table) => ({
  botNameIdx: uniqueIndex('idx_bot_commands_bot_name').on(table.botId, table.name),
}));

/** One slash-command invocation, kept until it expires so only the invoked bot can answer it. */
export const interactions = sqliteTable('interactions', {
  id: text('id').primaryKey(),
  botId: text('bot_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  channelId: text('channel_id'),
  dmChannelId: text('dm_channel_id'),
  command: text('command').notNull(),
  /** JSON object of the validated option values. */
  options: text('options').notNull().default('{}'),
  createdAt: integer('created_at').notNull(),
  expiresAt: integer('expires_at').notNull(),
  responses: integer('responses').notNull().default(0),
}, (table) => ({
  expiresIdx: index('idx_interactions_expires_at').on(table.expiresAt),
}));

// Assets outlive personal collections so removing a favorite cannot break message history.
export const stickerAssets = sqliteTable('sticker_assets', {
  id: text('id').primaryKey(),
  createdAt: integer('created_at').notNull(),
});

export const personalStickers = sqliteTable('personal_stickers', {
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  stickerId: text('sticker_id').notNull().references(() => stickerAssets.id),
  name: text('name').notNull(),
  createdAt: integer('created_at').notNull(),
}, (table) => ({ pk: primaryKey({ columns: [table.userId, table.stickerId] }) }));

export const stickerPacks = sqliteTable('sticker_packs', {
  id: text('id').primaryKey(),
  name: text('name').notNull(),
  description: text('description'),
  /** Who the pack belongs to: a member's private album ('user'), or one space's album ('space'). Store packs predate scopes and read 'store'. */
  scopeType: text('scope_type', { enum: ['user', 'space', 'store'] }).notNull().default('store'),
  spaceId: text('space_id').references(() => spaces.id, { onDelete: 'cascade' }),
  creatorId: text('creator_id').references(() => users.id, { onDelete: 'set null' }),
  creatorName: text('creator_name'),
  coverAssetId: text('cover_asset_id').references(() => stickerAssets.id, { onDelete: 'set null' }),
  currentVersion: integer('current_version').notNull().default(1),
  status: text('status').notNull().default('draft'),
  reviewNotes: text('review_notes'),
  reviewedBy: text('reviewed_by').references(() => users.id, { onDelete: 'set null' }),
  reviewedAt: integer('reviewed_at'),
  createdAt: integer('created_at').notNull(),
  updatedAt: integer('updated_at').notNull(),
}, (table) => ({
  statusIdx: index('idx_sticker_packs_status').on(table.status),
  creatorIdx: index('idx_sticker_packs_creator').on(table.creatorId),
  scopeIdx: index('idx_sticker_packs_scope').on(table.scopeType, table.spaceId, table.creatorId),
  spacePackUnique: uniqueIndex('idx_sticker_packs_one_space_pack').on(table.spaceId).where(sql`${table.scopeType} = 'space'`),
}));

export const stickerPackVersions = sqliteTable('sticker_pack_versions', {
  id: text('id').primaryKey(),
  packId: text('pack_id').notNull().references(() => stickerPacks.id, { onDelete: 'cascade' }),
  version: integer('version').notNull(),
  name: text('name').notNull(),
  description: text('description'),
  coverAssetId: text('cover_asset_id').references(() => stickerAssets.id, { onDelete: 'set null' }),
  status: text('status').notNull().default('draft'),
  reviewNotes: text('review_notes'),
  reviewedBy: text('reviewed_by').references(() => users.id, { onDelete: 'set null' }),
  reviewedAt: integer('reviewed_at'),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  packVersionIdx: uniqueIndex('idx_pack_versions_unique').on(table.packId, table.version),
}));

export const stickerPackItems = sqliteTable('sticker_pack_items', {
  id: text('id').primaryKey(),
  packId: text('pack_id').notNull().references(() => stickerPacks.id, { onDelete: 'cascade' }),
  versionId: text('version_id').notNull().references(() => stickerPackVersions.id, { onDelete: 'cascade' }),
  assetId: text('asset_id').notNull().references(() => stickerAssets.id, { onDelete: 'restrict' }),
  name: text('name').notNull(),
  sortOrder: integer('sort_order').notNull().default(0),
  status: text('status').notNull().default('active'),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  packIdx: index('idx_sticker_pack_items_pack').on(table.packId),
  versionIdx: index('idx_sticker_pack_items_version').on(table.versionId),
  assetIdx: index('idx_sticker_pack_items_asset').on(table.assetId),
}));

export const userInstalledPacks = sqliteTable('user_installed_packs', {
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  packId: text('pack_id').notNull().references(() => stickerPacks.id, { onDelete: 'cascade' }),
  installedAt: integer('installed_at').notNull(),
}, (table) => ({
  pk: primaryKey({ columns: [table.userId, table.packId] }),
  userIdx: index('idx_user_installed_packs_user').on(table.userId),
}));

// Game icon assets: content-addressed WebP the desktop client extracted from
// the player's own machine and uploaded so an activity can carry an icon URL
// the uploader's own instance hosts. No third-party CDN is ever contacted.
export const gameIconAssets = sqliteTable('game_icon_assets', {
  id: text('id').primaryKey(),
  createdAt: integer('created_at').notNull(),
});

// The per-uploader rows the quota counts; the asset file is shared across
// uploaders when two machines extracted the very same bytes.
export const gameIcons = sqliteTable('game_icons', {
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  iconId: text('icon_id').notNull().references(() => gameIconAssets.id),
  createdAt: integer('created_at').notNull(),
}, (table) => ({ pk: primaryKey({ columns: [table.userId, table.iconId] }) }));

// Personal bookmarks: a frozen copy of a message plus the ids needed to open
// it. Everything lives on the instance that serves the message.
export const messageBookmarks = sqliteTable('message_bookmarks', {
  id: text('id').primaryKey(),
  userId: text('user_id').notNull().references(() => users.id, { onDelete: 'cascade' }),
  kind: text('kind', { enum: ['channel', 'dm'] }).notNull(),
  messageId: text('message_id').notNull(),
  channelId: text('channel_id').notNull(),
  spaceId: text('space_id'),
  content: text('content'),
  authorId: text('author_id').notNull(),
  authorName: text('author_name').notNull(),
  spaceName: text('space_name'),
  channelName: text('channel_name'),
  messageCreatedAt: integer('message_created_at').notNull(),
  createdAt: integer('created_at').notNull(),
}, (table) => ({
  // One bookmark per message per user: a second save of the same message is the same bookmark.
  uniqueMessage: uniqueIndex('idx_message_bookmarks_user_message').on(table.userId, table.kind, table.messageId),
  // The list: newest first, keyset-paged on (created_at, id), so a read touches the index only.
  listIdx: index('idx_message_bookmarks_user_created').on(table.userId, sql`created_at DESC`, sql`id DESC`),
  // "Which messages of this channel are bookmarked": bounded by the channel, not by the user's total.
  channelIdx: index('idx_message_bookmarks_user_channel').on(table.userId, table.kind, table.channelId),
}));

/**
 * The attachments of a bookmarked message. `source_*` name the original's files,
 * which belong to the original message and may no longer exist. `filename` and
 * `thumbnail_filename` are the bookmark's own copy: NULL while `copy_status` is
 * 'reference' (files are not copied yet), set when a copy exists. Only the own
 * copy is ever deleted with a bookmark.
 */
export const bookmarkAttachments = sqliteTable('bookmark_attachments', {
  id: text('id').primaryKey(),
  bookmarkId: text('bookmark_id').notNull().references(() => messageBookmarks.id, { onDelete: 'cascade' }),
  position: integer('position').notNull(),
  originalName: text('original_name').notNull(),
  mimetype: text('mimetype').notNull(),
  size: integer('size').notNull(),
  width: integer('width'),
  height: integer('height'),
  duration: real('duration'),
  playable: integer('playable', { mode: 'boolean' }),
  sourceFilename: text('source_filename').notNull(),
  sourceThumbnailFilename: text('source_thumbnail_filename'),
  filename: text('filename'),
  thumbnailFilename: text('thumbnail_filename'),
  copyStatus: text('copy_status', { enum: ['reference', 'copied', 'unavailable'] }).notNull().default('reference'),
}, (table) => ({
  bookmarkIdx: index('idx_bookmark_attachments_bookmark_id').on(table.bookmarkId),
}));
