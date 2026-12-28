// Written from `crates/protocol` by `pnpm protocol`. Do not edit.

import type { Bookmark, BookmarkKind } from '../bookmarks.js';
import type { ErrorDetails } from '../errors.js';
import type { SoundboardSound } from '../soundboard.js';
import type { AvatarColor, BotInteraction, EmbedField, EmbedProvider, EmbedType, EphemeralReply, SpaceLayoutItem } from '../types.js';

/** Why something was refused. */
export const ERROR_CODES = [
  'accent_color_invalid',
  'account_deleted',
  'account_deletion_blocked_owned_spaces',
  'account_deletion_password_incorrect',
  'admin_cannot_delete_self',
  'already_banned',
  'already_friends',
  'already_member',
  'already_owner',
  'attachment_invalid',
  'attachment_not_found',
  'attachment_not_owned',
  'avatar_color_invalid',
  'avatar_url_invalid',
  'ban_not_found',
  'banner_url_invalid',
  'bio_too_long',
  'bot_account_required',
  'bot_activity_invalid',
  'bot_limit_reached',
  'bot_name_invalid',
  'bot_not_found',
  'bot_permissions_invalid',
  'bot_permissions_not_requested',
  'bot_profile_owner_only',
  'bot_token_in_use',
  'bot_token_limit_reached',
  'bot_token_name_invalid',
  'bot_token_not_found',
  'bot_unavailable',
  'bots_cannot_invoke_commands',
  'bots_native_only',
  'bots_no_friends',
  'camera_bitrate_out_of_range',
  'camera_default_not_allowed',
  'camera_framerates_invalid',
  'camera_mode_invalid',
  'camera_resolutions_invalid',
  'cannot_change_own_roles',
  'cannot_change_unowned_permissions',
  'cannot_deny_unowned_permissions',
  'cannot_dm_self',
  'cannot_friend_self',
  'cannot_grant_unowned_permissions',
  'cannot_invite_self',
  'cannot_target_owner',
  'cannot_target_self',
  'category_name_length',
  'category_name_required',
  'category_not_found',
  'category_not_in_space',
  'channel_name_length',
  'channel_name_required',
  'channel_not_found',
  'channel_not_in_category',
  'channel_not_in_space',
  'channel_topic_invalid',
  'channel_topic_length',
  'channel_type_invalid',
  'cleanup_age_invalid',
  'command_not_found',
  'content_required',
  'content_too_long',
  'current_password_incorrect',
  'custom_status_too_long',
  'deleted_user_password_reset',
  'deleted_user_role_change',
  'disk_cleanup_age_out_of_range',
  'disk_cleanup_disabled',
  'disk_cleanup_target_out_of_range',
  'disk_cleanup_threshold_out_of_range',
  'display_name_empty',
  'display_name_too_long',
  'dm_call_in_progress',
  'dm_call_not_found',
  'dm_not_found',
  'dm_not_group',
  'dm_owner_only',
  'dm_target_required',
  'duplicate_users',
  'everyone_role_not_assignable',
  'everyone_role_not_deletable',
  'everyone_role_not_hoistable',
  'everyone_role_not_mentionable',
  'field_not_boolean',
  'file_not_found',
  'file_too_large',
  'forbidden',
  'friend_request_not_found',
  'friend_request_not_pending',
  'friend_request_not_recipient',
  'friend_request_not_sender',
  'friend_request_pending',
  'game_already_installed',
  'game_bundle_invalid',
  'game_channel_unavailable',
  'game_crashed',
  'game_disabled',
  'game_icon_collection_full',
  'game_icon_invalid_image',
  'game_icon_not_found',
  'game_manifest_changed',
  'game_manifest_invalid',
  'game_not_found',
  'game_room_not_found',
  'game_update_failed',
  'game_voice_required',
  'group_dm_includes_self',
  'group_dm_name_length',
  'group_dm_too_few_members',
  'group_dm_too_many_members',
  'icon_not_image',
  'icon_too_large',
  'icon_url_invalid',
  'incoming_request_exists',
  'instance_name_length',
  'instance_settings_missing',
  'instance_settings_reload_failed',
  'interaction_expired',
  'interaction_not_found',
  'interaction_responses_exceeded',
  'internal_error',
  'invalid_body',
  'invalid_credentials',
  'invalid_target',
  'invite_active',
  'invite_code_required',
  'invite_expiry_past',
  'invite_invalid',
  'invite_name_length',
  'invite_not_found',
  'invite_required',
  'juno_capacity',
  'juno_exists',
  'juno_full',
  'juno_host_required',
  'juno_in_progress',
  'juno_invalid_move',
  'juno_need_players',
  'juno_not_your_turn',
  'juno_player_required',
  'juno_stale',
  'juno_table_full',
  'juno_update_required',
  'juno_voice_required',
  'invite_revoked',
  'invite_still_unusable',
  'invite_uses_too_few',
  'join_request_decided',
  'join_request_not_found',
  'join_request_pending',
  'join_request_required',
  'last_admin_cannot_be_demoted',
  'layout_arrays_required',
  'media_cleanup_failed',
  'member_nickname_invalid',
  'member_not_found',
  'member_update_failed',
  'message_create_failed',
  'message_delete_forbidden',
  'message_edit_not_author',
  'message_empty',
  'message_lookup_failed',
  'message_not_found',
  'message_update_failed',
  'missing_permission',
  'new_owner_not_member',
  'new_owner_required',
  'no_fields_to_update',
  'not_a_friend',
  'not_dm_member',
  'not_found',
  'not_friends',
  'not_message_author',
  'not_space_member',
  'override_bits_invalid',
  'override_target_invalid',
  'override_target_required',
  'overrides_conflict',
  'owner_cannot_kick_self',
  'ownership_transfer_failed',
  'paging_cursor_conflict',
  'password_required',
  'password_too_long',
  'password_too_short',
  'password_unchanged',
  'permissions_invalid',
  'pin_limit_reached',
  'pin_not_found',
  'poke_target_no_access',
  'position_invalid',
  'push_disabled',
  'rate_limited',
  'recipient_deleted',
  'registration_closed',
  'reply_target_invalid',
  'role_hierarchy',
  'role_ids_invalid',
  'role_managed_by_bot',
  'role_name_required',
  'role_name_taken',
  'role_not_in_space',
  'role_permissions_conflict',
  'soundboard_deafened',
  'soundboard_disabled',
  'soundboard_duration_limit',
  'soundboard_full',
  'soundboard_invalid_audio',
  'soundboard_muted',
  'soundboard_not_found',
  'soundboard_voice_required',
  'space_afk_invalid_channel',
  'space_afk_invalid_timeout',
  'space_create_failed',
  'space_creation_disabled',
  'space_load_failed',
  'space_name_length',
  'space_name_required',
  'space_not_found',
  'space_not_requestable',
  'space_owner_cannot_leave',
  'space_owner_display_invalid',
  'space_owner_only',
  'space_owner_title_invalid',
  'space_update_failed',
  'space_visibility_invalid',
  'status_invalid',
  'sticker_collection_full',
  'sticker_invalid_image',
  'sticker_limit_out_of_range',
  'sticker_name_invalid',
  'sticker_not_found',
  'sticker_not_local',
  'sticker_pack_invalid_state',
  'sticker_pack_limit_exceeded',
  'sticker_pack_not_found',
  'sticker_pixel_limit_exceeded',
  'storage_cleanup_failed',
  'storage_orphans_failed',
  'storage_stats_failed',
  'streaming_bitrate_matrix_invalid',
  'streaming_bitrate_matrix_key_invalid',
  'streaming_bitrate_matrix_value_invalid',
  'streaming_bitrate_step_out_of_range',
  'streaming_framerates_invalid',
  'streaming_framerates_required',
  'streaming_max_bitrate_out_of_range',
  'streaming_max_framerate_invalid',
  'streaming_max_resolution_invalid',
  'streaming_min_bitrate_not_below_max',
  'streaming_min_bitrate_out_of_range',
  'streaming_resolutions_invalid',
  'streaming_resolutions_required',
  'system_message_immutable',
  'target_not_dm_member',
  'unauthorized',
  'upload_conflict',
  'upload_limit_out_of_range',
  'upload_session_cleanup_failed',
  'user_already_deleted',
  'user_banned',
  'user_create_failed',
  'user_id_required',
  'user_not_found',
  'user_owns_spaces',
  'username_characters_invalid',
  'username_confirmation_mismatch',
  'username_confirmation_required',
  'username_invalid',
  'username_length_invalid',
  'username_required',
  'username_taken',
  'username_too_long',
  'users_not_found',
  'validation_failed',
  'bot_voice_limit',
  'voice_bitrate_invalid',
  'voice_bitrate_text_channel',
  'voice_channel_required',
  'voice_connect_forbidden',
  'voice_disabled',
  'voice_move_forbidden',
  'voice_not_connected',
  'voice_not_on_yourself',
  'webhook_limit_reached',
] as const;

export type ErrorCode = (typeof ERROR_CODES)[number];

/**
 * A direct call that is going on.
 */
export type ActiveCall = {
  dmChannelId: string;
  callerId: string;
  participants: Array<string>;
  startedAt: number;
  state: CallState;
  /** When it ends unless the other one comes back. */
  waitingUntil?: number;
};

/**
 * Something somebody is doing.
 */
export type Activity = {
  /** What kind of thing. */
  type: ActivityKind;
  /** What it is called. */
  name: string;
  /** First line below the name. */
  details?: string;
  /** Second line below the name. */
  state?: string;
  /** Since when, until when. */
  timestamps?: ActivityTimestamps;
  /** Where in a song or video. */
  playback?: ActivityPlayback;
  /** Pictures. */
  assets?: ActivityAssets;
  /** Where to see it. */
  url?: string;
};

/**
 * Pictures of an [`Activity`] and what they show.
 */
export type ActivityAssets = { largeImage?: string; largeText?: string; smallImage?: string; smallText?: string };

/**
 * The kinds of [`Activity`].
 */
export type ActivityKind = 'custom' | 'playing' | 'listening' | 'watching' | 'streaming';

/**
 * How far a song or video is.
 */
export type ActivityPlayback = { positionMs: number; durationMs?: number };

/**
 * When an [`Activity`] began and ends, in milliseconds since 1970.
 */
export type ActivityTimestamps = { start?: number; end?: number };

/**
 * A file of a message.
 */
export type Attachment = {
  id: string;
  messageId: string | null;
  filename: string;
  originalName: string;
  mimetype: string;
  size: number;
  thumbnailFilename: string | null;
  width: number | null;
  height: number | null;
  duration: number | null;
  playable: boolean | null;
  createdAt: number;
};

/**
 * Whether a direct call was answered.
 */
export type CallState = 'ringing' | 'active';

/**
 * Channels that belong together.
 */
export type Category = {
  id: string;
  spaceId: string;
  name: string;
  position: number;
  isPrivate: boolean;
  createdAt: number;
};

/**
 * A channel of a space.
 */
export type Channel = {
  /** Its id. */
  id: string;
  /** Its space. */
  spaceId: string;
  /** Its name. */
  name: string;
  /** What it is for. */
  type: ChannelKind;
  /** What it is about. */
  topic: string | null;
  /** Its place among its neighbours. */
  position: number;
  /** Its category. */
  categoryId: string | null;
  /** Whether somebody without a role cannot see it. */
  isPrivate: boolean;
  /** Audio quality of a voice channel. */
  voiceBitrateKbps?: number;
  /** When it was created. */
  createdAt: number;
  /** The newest message a person wrote in it. Left out where it is not looked up. */
  lastMessageId?: string | null;
  /** What the reader can do in it. */
  myPermissions?: string;
};

/**
 * What a channel is for.
 */
export type ChannelKind = 'text' | 'voice';

/**
 * What a client says over the WebSocket.
 */
export type ClientEvent =
  | {
      type: 'auth';
      token: string;
      /** Whether to keep the session for a while when the connection breaks. */
      resumable?: boolean;
    }
  | { type: 'resume'; token: string; session: string; seen: number }
  | { type: 'ping'; seen?: number | null }
  | { type: 'message_create'; channelId: string; content: string; replyToId?: string | null }
  | { type: 'message_edit'; messageId: string; content: string }
  | { type: 'message_delete'; messageId: string }
  | { type: 'channel_poke'; channelId: string; targetUserId: string }
  | { type: 'typing_start'; channelId: string }
  | {
      type: 'dm_message_create';
      dmChannelId: string;
      content?: string | null;
      attachments?: Array<string>;
      replyToId?: string | null;
    }
  | { type: 'dm_message_edit'; messageId: string; content: string }
  | { type: 'dm_message_delete'; messageId: string }
  | { type: 'dm_typing_start'; dmChannelId: string }
  | { type: 'reaction_add'; messageId: string; emoji: string }
  | { type: 'reaction_remove'; messageId: string; emoji: string }
  | { type: 'channel_ack'; channelId: string; messageId: string }
  | { type: 'mark_unread'; channelId: string; messageId: string }
  | { type: 'unread_count'; channelIds: Array<string> }
  | { type: 'presence_update'; status: Status }
  | { type: 'activity_update'; activities: Array<Activity> }
  | { type: 'voice_join'; channelId: string }
  | { type: 'voice_leave' }
  | { type: 'voice_status' } & Omit<VoiceStatus, 'game'> & { game?: Omit<VoiceGame, 'name'> }
  | { type: 'voice_space_mute'; userId: string; muted: boolean; channelId?: string | null }
  | { type: 'voice_space_deafen'; userId: string; deafened: boolean; channelId?: string | null }
  | { type: 'voice_move'; userId: string; targetChannelId: string }
  | { type: 'voice_disconnect'; userId: string; channelId?: string | null }
  | { type: 'voice_media'; id: number; request: MediaRequest }
  | { type: 'bot_voice_join'; channelId: string }
  | { type: 'bot_voice_leave'; channelId: string }
  | {
      type: 'bot_voice_sound';
      channelId: string;
      /** An Opus packet, as base64. */
      opus: string;
    }
  | { type: 'dm_call_start'; dmChannelId: string }
  | { type: 'dm_call_accept'; dmChannelId: string }
  | { type: 'dm_call_reject'; dmChannelId: string }
  | { type: 'dm_call_end'; dmChannelId: string };

/**
 * One of the two connections of a client: what it sends goes over one, what it
 * gets over the other.
 */
export type Direction = 'send' | 'receive';

/**
 * A conversation between people, outside a space.
 */
export type DmChannel = {
  id: string;
  ownerId: string | null;
  createdAt: number;
  members: Array<User>;
  lastMessage: DmPreview | null;
  name: string | null;
  icon: string | null;
  metadataUpdatedAt: number;
};

/**
 * The newest message of a direct conversation, for the list of them.
 */
export type DmPreview = {
  id: string;
  dmChannelId: string;
  userId: string;
  content: string | null;
  createdAt: number;
  type: MessageKind;
  attachments?: Array<PreviewAttachment>;
};

/**
 * The preview of a link, or a card of a webhook.
 */
export type Embed = {
  id: string;
  messageId: string | null;
  dmMessageId: string | null;
  url: string;
  embedType: EmbedType;
  provider: EmbedProvider | null;
  title: string | null;
  description: string | null;
  image: string | null;
  embedUrl: string | null;
  width: number | null;
  height: number | null;
  color: string | null;
  createdAt: number;
} & { author?: string; footer?: string; thumbnail?: string; fields?: EmbedField[] };

/**
 * The body of every answer that is not a success.
 */
export type ErrorBody = {
  /** What happened, in English. For people who read logs and write bots. */
  error: string;
  /** The HTTP status. */
  statusCode: number;
  /** What happened, for programs. */
  code: ErrorCode;
  /** Values that go with it. */
  details?: ErrorDetails;
  /** Seconds until it is worth trying again. */
  retryAfter?: number;
  /** What there was too much of. */
  rateLimitScope?: RateLimitScope;
};

/**
 * Somebody's friend.
 */
export type Friend = {
  id: string;
  username: string;
  displayName: string | null;
  avatar: string | null;
  banner: string | null;
  accentColor: string | null;
  avatarColor: AvatarColor | null;
  bio: string | null;
  status: Status;
  customStatus: string | null;
  createdAt: number;
  addedAt: number;
  isBot: boolean;
};

/**
 * Somebody asking somebody to be friends.
 */
export type FriendRequest = {
  id: string;
  fromId: string;
  toId: string;
  status: RequestStatus;
  createdAt: number;
  /** The other one of the two. */
  user?: User;
};

/**
 * A space as one of its members sees it.
 */
export type FullSpace = {
  /** The channels they can see. */
  channels: Array<Channel>;
  /** Every category. */
  categories: Array<Category>;
  /** Everybody in it. */
  members: Array<Member>;
  /** Every role, lowest first. */
  roles: Array<Role>;
  /** What they can do in the space. */
  myPermissions: string;
  id: string;
  name: string;
  icon: string | null;
  banner: string | null;
  avatarColor: AvatarColor | null;
  ownerId: string;
  ownerTitle: string | null;
  ownerDisplay: OwnerDisplay;
  inviteCode: string | null;
  visibility: Visibility;
  description: string | null;
  afkChannelId: string | null;
  afkTimeoutSeconds: number;
  createdAt: number;
};

/**
 * Somebody asking to join a space.
 */
export type JoinRequest = {
  id: string;
  spaceId: string;
  userId: string;
  message: string | null;
  status: RequestStatus;
  decidedBy: string | null;
  createdAt: number;
  decidedAt: number | null;
  user?: User;
};

/**
 * What a client is told about its media.
 */
export type MediaEvent =
  | {
      event: 'ready';
      /** `RtpCapabilities` of the server. */
      rtpCapabilities: unknown;
      /** `TransportOptions` of the connection for what the client sends. */
      send: unknown;
      /** The same for what it gets. */
      receive: unknown;
      /** What others send already. */
      tracks: Array<Track>;
    }
  | {
      event: 'answer';
      /** The number the client gave it. */
      id: number;
      /** What it asked for, if anything. */
      data?: unknown;
      /** Why it was refused, for a log. */
      error?: string;
    }
  | {
      event: 'track_added';
      /** Its id. */
      track: string;
      /** Whose it is. */
      userId: string;
      /** What it is. */
      source: Source;
    }
  | {
      event: 'track_removed';
      /** Which. */
      track: string;
    }
  | {
      event: 'receiving';
      /** Which track. */
      track: string;
      /** The id of what the client gets, `Consumer` of mediasoup-client. */
      id: string;
      /** `RtpParameters`. */
      rtpParameters: unknown;
    }
  | {
      event: 'wanted';
      /** What. */
      source: Source;
      /** Which of the sizes is the largest one somebody wants, from 0. `None` if nobody looks. */
      size: number | null;
    }
  | {
      event: 'watched';
      /** What. */
      source: Source;
      /** Everybody who does, by their id. */
      by: Array<string>;
    }
  | { event: 'unavailable' };

/**
 * What a client asks about its media. Each gets one [`MediaEvent::Answer`].
 */
export type MediaRequest =
  | {
      type: 'listen';
      /** `RtpCapabilities` of mediasoup-client. */
      rtpCapabilities: unknown;
    }
  | {
      type: 'connect';
      /** Which. */
      direction: Direction;
      /** `DtlsParameters`. */
      dtlsParameters: unknown;
    }
  | {
      type: 'restart';
      /** Of which connection. */
      direction: Direction;
    }
  | {
      type: 'publish';
      /** What it is. Each only once at a time. */
      source: Source;
      /** `RtpParameters`. */
      rtpParameters: unknown;
      /** How large each size of a picture is that is sent at once, smallest first, in pixels on the longer side. */
      sizes?: Array<number>;
    }
  | {
      type: 'pause';
      /** What. */
      source: Source;
      /** Whether to stop. */
      paused: boolean;
    }
  | {
      type: 'unpublish';
      /** What. */
      source: Source;
    }
  | {
      type: 'watch';
      /** Which. */
      track: string;
      /** How large it is drawn, in device pixels on the longer side. The server picks the smallest picture that fills it. */
      size: number;
    }
  | {
      type: 'drawing';
      /** Which. */
      track: string;
    }
  | {
      type: 'unwatch';
      /** Which. */
      track: string;
    };

/**
 * Somebody in a space.
 */
export type Member = {
  spaceId: string;
  userId: string;
  nickname: string | null;
  joinedAt: number;
  user: User;
  roles: Array<Role>;
};

/**
 * A message with everything needed to show it.
 */
export type Message = {
  /** Its id. */
  id: string;
  /** Who it is from. */
  userId: string;
  /** The message it answers. */
  replyToId: string | null;
  /** Its text. JSON for a system message. */
  content: string | null;
  /** Who wrote it. */
  type: MessageKind;
  /** When its text last changed. */
  editedAt: number | null;
  /** When it was sent. */
  createdAt: number;
  /** Whether it mentions everyone, and was allowed to. */
  mentionEveryone?: boolean;
  /** The roles it mentions, and was allowed to. */
  mentionRoleIds?: Array<string>;
  /** The webhook that sent it. */
  webhookId?: string;
  /** The name of that webhook. */
  webhookName?: string;
  /** Its author. */
  user: User;
  /** Its files. */
  attachments: Array<Attachment>;
  /** Previews of its links. */
  embeds: Array<Embed>;
  /** Who reacted with what. */
  reactions: Array<Reaction>;
  /** The message it answers. */
  replyTo?: Message | null;
  /** The conversation. */
  channelId: string;
  /** The conversation again, if it is a direct one. */
  dmChannelId?: string;
};

/**
 * Who wrote a message: a person, or the server telling what happened.
 */
export type MessageKind = 'user' | 'system';

/**
 * What to be told about.
 */
export type NotificationLevel = 'all' | 'mentions' | 'nothing';

/**
 * What somebody wants to be told about a space or one of its channels.
 */
export type NotificationSetting = {
  /** The space. */
  spaceId: string;
  /** The channel, or the whole space. */
  channelId: string | null;
  /** About what. `None` leaves it to the space, or to the default. */
  level: NotificationLevel | null;
  /** Whether nothing at all. */
  muted: boolean;
  /** Until when. */
  mutedUntil: number | null;
  /** Whether `@everyone` does not count as a mention. Only for a space. */
  suppressEveryone?: boolean;
  /** Whether mentions of a role do not count. Only for a space. */
  suppressRoles?: boolean;
  /** When it last changed. */
  updatedAt: number;
};

/**
 * Settings of an account that only its owner sees.
 */
export type OwnSettings = {
  /** Whether others see what it is doing. */
  showActivity: boolean;
  /** Whether ids and similar are offered for copying. */
  developerMode: boolean;
};

/**
 * How the owner appears among the members.
 */
export type OwnerDisplay = {
  /** In a group of their own. */
  hoisted: boolean;
  /** The colour of their name. */
  color: string | null;
  /** Whether that colour wins over the one of a role. */
  colorOverridesRoles: boolean;
  /** With a crown. */
  crown: boolean;
  /** Whether the title can be mentioned. */
  mentionable: boolean;
};

/**
 * A file in a [`DmPreview`].
 */
export type PreviewAttachment = {
  /** Its media type. */
  type: string;
  /** The name it was uploaded with. */
  filename: string;
};

/**
 * What a limit is about, so that a client knows what else has to wait.
 */
export type RateLimitScope = 'transport' | 'http' | 'action';

/**
 * One person's reaction with one emoji.
 */
export type Reaction = { id: string; messageId: string; userId: string; emoji: string; createdAt: number; user?: User };

/**
 * How far somebody has read a conversation.
 */
export type ReadState = {
  /** Which conversation. */
  channelId: string;
  /** The newest message they have seen. */
  lastReadMessageId: string;
};

/**
 * Everything a new session starts from.
 */
export type Ready = {
  /** What to say to resume it. Only for a resumable session. */
  session?: string;
  user: User;
  spaces: Array<FullSpace>;
  dmChannels: Array<DmChannel>;
  folders: Array<SpaceFolder>;
  spaceLayout: SpaceLayoutItem[] | null;
  layoutUpdatedAt?: number;
  sidebarDms: Array<string>;
  readStates: Array<ReadState>;
  unreadCounts: Record<string, number>;
  unreadMentionCounts: Record<string, number>;
  activeCalls: Array<ActiveCall>;
  userActivities: Record<string, Array<Activity>>;
  supportsPoke: boolean;
  supportsGames: boolean;
  supportsSendKeys: boolean;
  /** The people in each channel. */
  voiceStates: Record<string, Array<string>>;
  /** How long each call has been going on. */
  voiceChannelElapsedSeconds: Record<string, number>;
  /** What each of them has switched on. */
  voiceUserStates: Record<string, VoiceStatus>;
  /** What is imposed on them. Keyed `space:user`. */
  spaceVoiceStates: Record<string, VoiceRestriction>;
};

/**
 * What became of a request to be friends or to join.
 */
export type RequestStatus = 'pending' | 'accepted' | 'declined';

/**
 * A role of a space.
 */
export type Role = {
  /** Its id. */
  id: string;
  /** Its space. */
  spaceId: string;
  /** Its name. */
  name: string;
  /** The colour it gives. */
  color: string;
  /** Higher ones outrank lower ones. */
  position: number;
  /** What it allows. Only for people who manage roles. */
  permissions?: string;
  /** Whether everybody has it. */
  isEveryone: boolean;
  /** Whether anybody can mention it. */
  mentionable: boolean;
  /** Whether its members are listed apart. */
  hoisted: boolean;
  /** When it was created. */
  createdAt: number;
  /** The bot it belongs to. */
  managedBotId?: string;
};

/**
 * What the server says over the WebSocket.
 */
export type ServerEvent =
  | { type: 'ready' } & Ready
  | { type: 'resumed' }
  | { type: 'pong' }
  | {
      type: 'error';
      message: string;
      code: ErrorCode;
      details?: ErrorDetails;
      retryAfter?: number;
      /** The call that was refused. */
      dmChannelId?: string;
    }
  | { type: 'message_created'; message: Message }
  | { type: 'message_updated'; message: Message }
  | { type: 'message_deleted'; messageId: string; channelId: string }
  | { type: 'channel_poke'; message: Message }
  | {
      type: 'message_pinned';
      channelId: string;
      messageId: string;
      pinnedById: string | null;
      createdAt: number;
      systemMessage: Message;
    }
  | { type: 'message_unpinned'; channelId: string; messageId: string }
  | { type: 'pins_ack'; channelId: string; seenAt: number }
  | { type: 'typing'; channelId: string; userId: string; username: string }
  | { type: 'reaction_added'; messageId: string; reaction: Reaction }
  | { type: 'reaction_removed'; messageId: string; userId: string; emoji: string }
  | { type: 'embeds_resolved'; messageId: string; channelId: string; embeds: Array<Embed> }
  | {
      type: 'channel_unread_count';
      counts: Record<string, number>;
      mentionCounts?: Record<string, number>;
    }
  | { type: 'channel_ack'; channelId: string; messageId: string }
  | { type: 'mark_unread'; channelId: string; messageId: string }
  | { type: 'bookmark_added'; bookmark: Bookmark }
  | { type: 'bookmark_removed'; kind: BookmarkKind; channelId: string; messageId: string }
  | { type: 'dm_message_created'; message: Message & { dmChannelId: string } }
  | { type: 'dm_message_updated'; message: Message & { dmChannelId: string } }
  | { type: 'dm_message_deleted'; messageId: string; dmChannelId: string }
  | { type: 'dm_typing'; dmChannelId: string; userId: string; username: string }
  | { type: 'dm_typing_stop'; dmChannelId: string; userId: string }
  | { type: 'dm_embeds_resolved'; messageId: string; dmChannelId: string; embeds: Array<Embed> }
  | { type: 'dm_channel_created'; dmChannel: DmChannel }
  | { type: 'dm_channel_closed'; dmChannelId: string }
  | { type: 'dm_channel_updated'; dmChannelId: string; name: string | null; icon: string | null }
  | { type: 'dm_member_added'; dmChannelId: string; user: User }
  | { type: 'dm_member_removed'; dmChannelId: string; userId: string }
  | { type: 'dm_owner_updated'; dmChannelId: string; newOwnerId: string }
  | { type: 'sidebar_dms_updated'; dmChannelIds: Array<string> }
  | { type: 'presence_update'; userId: string; status: Status; activities?: Array<Activity> }
  | { type: 'user_updated'; user: User }
  | { type: 'friend_request_received'; request: FriendRequest }
  | { type: 'friend_request_sent'; request: FriendRequest }
  | { type: 'friend_request_accepted'; friend: Friend; requestId: string }
  | { type: 'friend_request_cancelled'; requestId: string; userId: string }
  | { type: 'friend_request_declined'; requestId: string; userId: string }
  | { type: 'friend_removed'; userId: string }
  | { type: 'space_updated'; space: Space }
  | { type: 'space_access_changed'; spaceId: string }
  | {
      type: 'space_layout_updated';
      layout: SpaceLayoutItem[];
      folders: Array<SpaceFolder>;
      updatedAt?: number;
    }
  | { type: 'member_joined'; spaceId: string; member: Member }
  | { type: 'member_updated'; spaceId: string; member: Member }
  | { type: 'member_left'; spaceId: string; userId: string }
  | { type: 'member_banned'; spaceId: string; reason: string | null }
  | { type: 'join_request_received'; request: JoinRequest }
  | { type: 'join_request_accepted'; request: JoinRequest; space: FullSpace }
  | { type: 'join_request_declined'; request: JoinRequest }
  | { type: 'channel_created'; channel: Channel; spaceId: string }
  | { type: 'channel_updated'; channel: Channel; spaceId: string }
  | { type: 'channel_deleted'; channelId: string; spaceId: string }
  | {
      type: 'channel_layout_updated';
      spaceId: string;
      channels: Array<Channel>;
      categories: Array<Category>;
    }
  | { type: 'category_created'; category: Category; spaceId: string }
  | { type: 'category_updated'; category: Category; spaceId: string }
  | { type: 'category_deleted'; categoryId: string; spaceId: string }
  | { type: 'notification_settings_updated'; setting: NotificationSetting }
  | { type: 'instance_settings_updated'; spaceCreationOpen: boolean }
  | {
      type: 'voice_state_update';
      channelId: string;
      userId: string;
      action: 'join' | 'leave';
      channelElapsedSeconds?: number;
    }
  | {
      type: 'voice_status_update';
      userId: string;
      channelId: string;
      isMuted: boolean;
      isDeafened: boolean;
      isCameraOn: boolean;
      isScreenSharing: boolean;
      game?: VoiceGame;
    }
  | {
      type: 'space_voice_state';
      spaceId: string;
      /** The people in each channel. */
      voiceStates: Record<string, Array<string>>;
      /** How long each call has been going on. */
      voiceChannelElapsedSeconds: Record<string, number>;
      /** What each of them has switched on. */
      voiceUserStates: Record<string, VoiceStatus>;
      /** What is imposed on them. Keyed `space:user`. */
      spaceVoiceStates: Record<string, VoiceRestriction>;
    }
  | {
      type: 'voice_space_muted';
      userId: string;
      channelId: string;
      spaceId: string;
      muted: boolean;
      botSeat?: boolean;
    }
  | {
      type: 'voice_space_deafened';
      userId: string;
      channelId: string;
      spaceId: string;
      deafened: boolean;
      botSeat?: boolean;
    }
  | {
      type: 'voice_permission_muted';
      userId: string;
      spaceId: string;
      channelId?: string;
      muted: boolean;
    }
  | { type: 'voice_moved'; userId: string; oldChannelId: string; newChannelId: string }
  | { type: 'voice_media'; channelId: string } & ({
      event: 'ready';
      /** `RtpCapabilities` of the server. */
      rtpCapabilities: unknown;
      /** `TransportOptions` of the connection for what the client sends. */
      send: unknown;
      /** The same for what it gets. */
      receive: unknown;
      /** What others send already. */
      tracks: Array<Track>;
    } | {
      event: 'answer';
      /** The number the client gave it. */
      id: number;
      /** What it asked for, if anything. */
      data?: unknown;
      /** Why it was refused, for a log. */
      error?: string;
    } | {
      event: 'track_added';
      /** Its id. */
      track: string;
      /** Whose it is. */
      userId: string;
      /** What it is. */
      source: Source;
    } | {
      event: 'track_removed';
      /** Which. */
      track: string;
    } | {
      event: 'receiving';
      /** Which track. */
      track: string;
      /** The id of what the client gets, `Consumer` of mediasoup-client. */
      id: string;
      /** `RtpParameters`. */
      rtpParameters: unknown;
    } | {
      event: 'wanted';
      /** What. */
      source: Source;
      /** Which of the sizes is the largest one somebody wants, from 0. `None` if nobody looks. */
      size: number | null;
    } | {
      event: 'watched';
      /** What. */
      source: Source;
      /** Everybody who does, by their id. */
      by: Array<string>;
    } | { event: 'unavailable' })
  | {
      type: 'voice_roster_move';
      spaceId: string;
      userId: string;
      oldChannelId: string;
      newChannelId: string;
      channelElapsedSeconds: number;
      permissionMuted: boolean;
    }
  | { type: 'voice_disconnected'; userId: string; channelId: string; reason?: 'displaced' | 'rejected' }
  | { type: 'dm_call_incoming'; dmChannelId: string; callerId: string; callerName: string }
  | { type: 'dm_call_accepted'; dmChannelId: string; answeredByUserId: string }
  | { type: 'dm_call_rejected'; dmChannelId: string }
  | { type: 'dm_call_waiting'; dmChannelId: string; endsAt: number | null }
  | { type: 'dm_call_ended'; dmChannelId: string }
  | { type: 'soundboard_updated'; spaceId: string }
  | { type: 'soundboard_play'; channelId: string; spaceId: string; sound: SoundboardSound }
  | {
      type: 'game_updated';
      channelId: string;
      gameId: string;
      roomId: string;
      roomListChanged?: boolean;
    }
  | { type: 'space_games_updated'; spaceId: string }
  | { type: 'interaction_created'; interaction: BotInteraction }
  | { type: 'interaction_ephemeral'; reply: EphemeralReply };

/**
 * What a track shows or sounds like.
 */
export type Source = 'microphone' | 'camera' | 'screen' | 'screen_audio';

/**
 * A space without what is in it.
 */
export type Space = {
  id: string;
  name: string;
  icon: string | null;
  banner: string | null;
  avatarColor: AvatarColor | null;
  ownerId: string;
  ownerTitle: string | null;
  ownerDisplay: OwnerDisplay;
  inviteCode: string | null;
  visibility: Visibility;
  description: string | null;
  afkChannelId: string | null;
  afkTimeoutSeconds: number;
  createdAt: number;
};

/**
 * Spaces that somebody put together in their sidebar.
 */
export type SpaceFolder = {
  id: string;
  userId: string;
  name: string | null;
  color: string | null;
  position: number;
  spaceIds: Array<string>;
};

/**
 * How somebody appears to others.
 */
export type Status = 'online' | 'idle' | 'dnd' | 'offline';

/**
 * Something somebody sends.
 */
export type Track = {
  /** Its id. */
  track: string;
  /** Whose it is. */
  userId: string;
  /** What it is. */
  source: Source;
};

/**
 * An account as others see it, or as its owner does ([`User::own`]).
 */
export type User = {
  /** Its id. */
  id: string;
  /** The name it signs in with. */
  username: string;
  /** The name it shows. */
  displayName: string | null;
  /** URL of its picture. */
  avatar: string | null;
  /** URL of the picture behind its profile. */
  banner: string | null;
  /** Colour of its profile. */
  accentColor: string | null;
  /** Colour shown instead of a picture. */
  avatarColor: AvatarColor | null;
  /** What it says about itself. */
  bio: string | null;
  /** Whether it is there. */
  status: Status;
  /** What it wrote next to its status. */
  customStatus: string | null;
  /** Whether it manages the instance. */
  isAdmin: boolean;
  /** Only the id is left of a deleted account. */
  isDeleted?: boolean;
  /** Whether a program uses it. */
  isBot: boolean;
  /** Whether it can be found by people who share nothing with it. */
  discoverable: boolean;
  /** When its profile last changed. */
  profileUpdatedAt: number;
  /** When it was created. */
  createdAt: number;
} & Partial<OwnSettings>;

/**
 * Who can find and enter a space.
 */
export type Visibility = 'public' | 'request' | 'private';

/**
 * The game room somebody in a call has open.
 */
export type VoiceGame = {
  /** Which game. */
  gameId: string;
  /** Which of its rooms. */
  roomId: string;
  /** What the game is called. Filled in by the server. */
  name: string;
};

/**
 * What moderators and permissions impose on somebody in a call.
 */
export type VoiceRestriction = { spaceMuted: boolean; spaceDeafened: boolean; permissionMuted: boolean };

/**
 * What somebody in a call has switched on and off.
 */
export type VoiceStatus = {
  isMuted: boolean;
  isDeafened: boolean;
  isCameraOn: boolean;
  isScreenSharing: boolean;
  game?: VoiceGame;
};
