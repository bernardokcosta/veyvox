import type { FastifyReply } from 'fastify';
import type { ErrorCode, ErrorDetails } from '@veyvox/shared/src/errors';

/**
 * English text for every shared error code.
 *
 * This is the `error` field of the response: what logs show, and what a
 * client that predates the code displays. Clients that know the code show
 * their own localized text instead, so this copy never needs to be pretty
 * in more than one language. `{{min}}` and `{{max}}` are filled from the
 * details a route passes.
 */
export const ERROR_MESSAGES: Record<ErrorCode, string> = {
  juno_voice_required: 'Connect to this voice channel before opening Juno',
  juno_exists: 'There is already a Juno table in this channel',
  juno_capacity: 'This instance has reached its active game limit',
  juno_stale: 'The table has changed. Check the current turn and try again',
  juno_full: 'All six seats are occupied',
  juno_table_full: 'This table is full',
  juno_in_progress: 'This round has started. You can watch or join the next lobby',
  juno_player_required: 'Join the table first',
  juno_host_required: 'Only the table host can do this',
  juno_need_players: 'Start from the lobby with at least two players',
  juno_invalid_move: 'That move is not allowed',
  juno_not_your_turn: 'Wait for your turn',
  juno_update_required: 'Reload or update your client to play this enhanced Juno round',
  soundboard_disabled: 'The soundboard is disabled in this space',
  push_disabled: 'Push notifications are turned off on this server',
  soundboard_invalid_audio: 'Invalid audio or file size exceeds the upload limit',
  soundboard_duration_limit: 'Audio must be at most {{max}} seconds long',
  soundboard_full: 'The soundboard can hold at most {{max}} sounds',
  soundboard_not_found: 'Sound not found',
  soundboard_voice_required: 'Wait for the voice session to reconnect before playing a sound',
  soundboard_muted: 'A moderator or voice permission prevents you from playing sounds',
  soundboard_deafened: 'Enable voice audio before playing a sound',
  not_found: 'Not found',
  forbidden: 'Forbidden',
  unauthorized: 'Unauthorized',
  validation_failed: 'Validation failed',
  rate_limited: 'Too many requests',

  username_required: 'Username is required',
  password_required: 'Password is required',
  username_invalid: 'Username must be {{min}}-{{max}} lowercase alphanumeric/underscore characters',
  username_too_long: 'Usernames can be at most {{max}} characters',
  username_taken: 'Username is already taken',
  password_too_short: 'Password must be at least {{min}} characters',
  password_too_long: 'Password can be at most {{max}} characters',
  invalid_credentials: 'Invalid username or password',
  registration_closed: 'Registration is closed',
  invite_required: 'An invite is required to register',
  invite_invalid: 'Invite is invalid or expired',
  current_password_incorrect: 'Current password is incorrect',
  password_unchanged: 'New password must differ from the current password',
  display_name_too_long: 'Display name can be at most {{max}} characters',
  display_name_empty: 'Display name cannot be empty',
  bio_too_long: 'Bio can be at most {{max}} characters',
  custom_status_too_long: 'Custom status can be at most {{max}} characters',
  account_deletion_blocked_owned_spaces: 'Transfer or delete the spaces you own before deleting your account',
  account_deletion_password_incorrect: 'Password is incorrect',

  cannot_friend_self: 'You cannot add yourself as a friend',
  user_not_found: 'User not found',
  already_friends: 'You are already friends with this user',
  incoming_request_exists: 'This user has already sent you a friend request',

  recipient_deleted: "This user's account was deleted",

  // auth-users
  username_length_invalid: 'Username must be between {{min}} and {{max}} characters',
  username_characters_invalid: 'Username can only contain lowercase letters, numbers, and underscores',
  user_create_failed: 'Failed to create user',
  account_deleted: 'This account has been deleted',
  username_confirmation_required: 'Username confirmation is required',
  username_confirmation_mismatch: 'Username does not match',
  avatar_url_invalid: 'Avatar URL must be a relative upload path or http/https URL',
  banner_url_invalid: 'Banner URL must be a relative upload path or http/https URL',
  accent_color_invalid: 'Accent color must be a valid hex color (e.g. #ff0000)',
  avatar_color_invalid: 'Invalid avatar color',
  status_invalid: 'Invalid status',
  no_fields_to_update: 'No fields to update',
  // dm
  dm_target_required: 'userId is required',
  cannot_dm_self: 'Cannot create DM with yourself',
  group_dm_too_few_members: 'users must contain at least {{min}} entries',
  group_dm_too_many_members: 'Group DMs are limited to {{max}} members',
  users_not_found: 'One or more users not found',
  duplicate_users: 'Duplicate users',
  group_dm_includes_self: 'Do not include yourself; you are added automatically',
  not_a_friend: 'You can only add friends to group DMs',
  dm_not_found: 'DM channel not found',
  dm_not_group: 'This is a 1-on-1 DM; that action needs a group DM',
  not_dm_member: 'You are not a member of this DM channel',
  dm_owner_only: 'Only the group owner can do that',
  group_dm_name_length: 'Group DM name must be between {{min}} and {{max}} characters',
  icon_url_invalid: 'Invalid icon URL',
  attachment_not_found: 'Attachment not found',
  attachment_not_owned: 'You do not own this attachment',
  icon_not_image: 'Icon must be an image',
  icon_too_large: 'Icon must be smaller than {{max}} MB',
  already_member: 'You are already a member',
  owner_cannot_kick_self: 'Owners cannot kick themselves; use leave instead',
  target_not_dm_member: 'Target user is not a member of this DM channel',
  new_owner_required: 'newOwnerId is required',
  already_owner: 'Cannot transfer to current owner',
  invalid_body: 'Invalid request body',
  invalid_target: 'Invalid target',
  cannot_invite_self: 'Cannot invite yourself',
  message_lookup_failed: 'Failed to load the message after saving it',
  content_required: 'Message must have content or attachments',
  content_too_long: 'Message content must be {{max}} characters or less',
  reply_target_invalid: 'Invalid reply target',
  attachment_invalid: 'Invalid or already-used attachment',
  message_create_failed: 'Failed to create message',
  message_update_failed: 'Failed to update message',
  message_not_found: 'Message not found',
  not_message_author: 'You can only edit or delete your own messages',
  system_message_immutable: 'System messages cannot be edited',
  // admin-settings
  field_not_boolean: '{{field}} must be a boolean',
  instance_settings_missing: 'Instance settings not initialized',
  instance_settings_reload_failed: 'Failed to read updated settings',
  instance_name_length: 'Instance name must be {{min}}-{{max}} characters',
  upload_limit_out_of_range: 'maxUploadSizeMb must be a positive integer ({{min}} - {{max}})',
  sticker_limit_out_of_range: 'maxStickerSizeMb must be a positive integer ({{min}} - {{max}})',
  streaming_max_bitrate_out_of_range: 'maxBitrateKbps must be between {{min}} and {{max}}',
  streaming_min_bitrate_out_of_range: 'minBitrateKbps must be between {{min}} and {{max}}',
  streaming_bitrate_step_out_of_range: 'bitrateStepKbps must be between {{min}} and {{max}}',
  streaming_min_bitrate_not_below_max: 'minBitrateKbps must be less than maxBitrateKbps',
  streaming_resolutions_required: 'allowedResolutions must be a non-empty array',
  streaming_resolutions_invalid: 'Invalid resolutions: {{invalid}}. Allowed: {{allowed}}',
  streaming_framerates_required: 'allowedFramerates must be a non-empty array',
  streaming_framerates_invalid: 'Invalid framerates: {{invalid}}. Allowed: {{allowed}}',
  streaming_max_resolution_invalid: 'maxResolution must be one of: {{allowed}}',
  streaming_max_framerate_invalid: 'maxFramerate must be one of: {{allowed}}',
  streaming_bitrate_matrix_invalid: 'bitrateMatrixOverrides must be an object or null',
  streaming_bitrate_matrix_key_invalid: 'Invalid matrix key: "{{key}}". Keys must be {resolution}_{framerate}, e.g. "1080_60"',
  streaming_bitrate_matrix_value_invalid: 'Invalid value for "{{key}}": must be a positive number up to {{max}} kbps',
  storage_stats_failed: 'Failed to compute storage stats: {{reason}}',
  storage_orphans_failed: 'Failed to list orphaned files: {{reason}}',
  storage_cleanup_failed: 'Cleanup failed: {{reason}}',
  media_cleanup_failed: 'Media cleanup failed: {{reason}}',
  upload_session_cleanup_failed: 'Tus cleanup failed: {{reason}}',
  cleanup_age_invalid: '{{field}} must be a positive number',
  disk_cleanup_threshold_out_of_range: 'The start level must be a whole number between {{min}} and {{max}}',
  disk_cleanup_target_out_of_range: 'The level to clean down to must be a whole number between {{min}} and {{max}}',
  disk_cleanup_age_out_of_range: 'The age must be a whole number of days between {{min}} and {{max}}',
  disk_cleanup_disabled: 'Automatic disk cleanup is turned off',
  deleted_user_role_change: 'Cannot change role of a deleted user',
  deleted_user_password_reset: 'Cannot reset password of a deleted user',
  user_already_deleted: 'User is already deleted',
  last_admin_cannot_be_demoted: 'Cannot demote the last admin',
  admin_cannot_delete_self: 'Use account settings to delete your own account',
  user_owns_spaces: 'User owns spaces. Transfer ownership first',
  // social-explore
  friend_request_pending: 'A friend request is already pending',
  friend_request_not_found: 'Friend request not found',
  friend_request_not_recipient: 'You can only manage requests sent to you',
  friend_request_not_sender: 'You can only cancel requests you sent',
  friend_request_not_pending: 'Can only cancel pending requests',
  not_friends: 'You are not friends with this user',
  space_not_found: 'Space not found',
  space_not_requestable: 'This space does not accept join requests',
  space_load_failed: 'Failed to load space',
  user_banned: 'You are banned from this space',
  missing_permission: 'Missing {{permission}} permission',
  join_request_pending: 'You already have a pending request for this space',
  join_request_not_found: 'Join request not found',
  join_request_decided: 'This request has already been decided',
  // personal stickers
  sticker_invalid_image: 'Upload a PNG, JPEG, WebP or GIF image of at most {{max}} MB',
  sticker_pixel_limit_exceeded: 'The image has too many animation frames or its resolution is too high',
  sticker_not_local: 'Only stickers from this instance can be added to a collection',
  sticker_not_found: 'Sticker not found',
  sticker_collection_full: 'A sticker collection holds at most {{max}} stickers',
  sticker_name_invalid: 'Sticker names can be 1 to {{max}} characters on one line, with at least one visible character and no control characters.',
  // sticker store
  sticker_pack_not_found: 'Sticker pack not found',
  sticker_pack_invalid_state: 'Sticker pack is not in a valid state for this action',
  sticker_pack_limit_exceeded: 'Sticker pack has reached the maximum number of stickers',
  // game icons
  game_icon_invalid_image: 'Upload a PNG, JPEG or WebP image of at most {{max}} MB',
  game_icon_not_found: 'Game icon not found',
  game_icon_collection_full: 'A game icon collection holds at most {{max}} icons',
  // game plugin platform
  game_not_found: 'Game not found',
  game_disabled: 'This game is disabled in this space',
  game_manifest_invalid: 'Invalid game manifest',
  game_bundle_invalid: 'Invalid or corrupted game bundle',
  game_already_installed: 'This game is already installed',
  game_room_not_found: 'Game room not found',
  game_voice_required: 'Connect to this voice channel before joining a game',
  game_update_failed: 'Failed to update game',
  game_crashed: 'The game stopped unexpectedly',
  game_manifest_changed: 'The game manifest changed since it was shown',
  // spaces
  space_creation_disabled: 'Creating new spaces is disabled on this instance',
  space_owner_title_invalid: 'Owner titles can be 1 to {{max}} characters on one line, with at least one visible character and no control characters.',
  space_owner_display_invalid: 'Owner display settings take true or false for each switch, and a #rrggbb colour or null for the colour.',
  member_nickname_invalid: 'Nicknames can be at most {{max}} characters on one line, with at least one visible character and no control characters.',
  space_name_required: 'Space name is required',
  space_name_length: 'Space name must be between {{min}} and {{max}} characters',
  space_create_failed: 'Failed to create space',
  not_space_member: 'You are not a member of this space',
  space_visibility_invalid: 'Visibility must be "public", "request", or "private"',
  space_afk_invalid_channel: 'The AFK channel must be a voice channel of this space',
  space_afk_invalid_timeout: 'The AFK timeout must be one of the offered values',
  space_update_failed: 'Failed to update space',
  space_owner_only: 'Only the space owner can do that',
  invite_code_required: 'Invite code is required',
  invite_not_found: 'Invalid invite code',
  join_request_required: 'This space takes join requests; send one and a manager will review it',
  cannot_change_own_roles: 'You cannot change your own roles',
  role_ids_invalid: 'roleIds must be an array of role IDs',
  member_not_found: 'Member not found',
  role_not_in_space: 'Role {{roleId}} does not belong to this space',
  everyone_role_not_assignable: '@everyone role is implicit and cannot be assigned',
  everyone_role_not_mentionable: '@everyone is mentioned by keyword and cannot be marked mentionable',
  everyone_role_not_hoistable: '@everyone holds every member and cannot be listed as a separate group',
  member_update_failed: 'Failed to update member',
  space_owner_cannot_leave: 'Space owner cannot leave. Transfer ownership or delete the space.',
  cannot_target_owner: 'The space owner cannot be removed or banned',
  cannot_target_self: 'You cannot do that to yourself',
  role_hierarchy: 'You can only do that to members and roles ranked below your highest role',
  permissions_invalid: 'Invalid permissions value',
  role_permissions_conflict: "Someone else changed this role's permissions since they were loaded. Load them again and review them before saving.",
  role_name_taken: 'A role with this name already exists',
  role_name_required: 'Role name cannot be empty',
  everyone_role_not_deletable: 'Cannot delete the @everyone role',
  new_owner_not_member: 'New owner must be a member of the space',
  ownership_transfer_failed: 'Failed to transfer ownership',
  user_id_required: 'userId is required',
  already_banned: 'User is already banned',
  ban_not_found: 'Ban not found',
  // channels-messages
  channel_not_found: 'Channel not found',
  category_not_found: 'Category not found',
  channel_name_required: 'Channel name is required',
  channel_name_length: 'Channel name must be between {{min}} and {{max}} characters',
  channel_topic_invalid: 'Channel topic must be a string',
  channel_topic_length: 'Channel topic can be at most {{max}} characters',
  channel_type_invalid: 'Channel type must be "text" or "voice"',
  voice_bitrate_invalid: 'Voice quality must be one of the {{allowed}} kbps presets',
  voice_bitrate_text_channel: 'Only voice channels have a voice quality',
  camera_mode_invalid: 'Camera mode must be "fixed" or "user-choice"',
  camera_resolutions_invalid: 'Camera resolutions must be chosen from {{allowed}}',
  camera_framerates_invalid: 'Camera framerates must be chosen from {{allowed}}',
  camera_bitrate_out_of_range: 'Camera bitrate must be a whole number of kbps between {{min}} and {{max}}',
  camera_default_not_allowed: 'The camera default {{field}} is not in the allowed list',
  category_not_in_space: 'Category {{id}} does not belong to this space',
  channel_not_in_space: 'Channel {{id}} does not belong to this space',
  channel_not_in_category: 'This channel is not in a category',
  position_invalid: 'Position must be a non-negative number',
  override_target_invalid: 'targetType must be "role" or "member"',
  override_target_required: 'targetId is required',
  override_bits_invalid: 'allow and deny must be valid decimal integer strings',
  overrides_conflict: 'Someone else changed this override since it was loaded. Load it again and review it before saving.',
  cannot_grant_unowned_permissions: 'Cannot grant permissions you do not possess',
  cannot_deny_unowned_permissions: 'Cannot deny permissions you do not possess',
  cannot_change_unowned_permissions: 'Cannot change permissions you do not possess',
  category_name_required: 'Category name is required',
  category_name_length: 'Category name must be between {{min}} and {{max}} characters',
  layout_arrays_required: 'channels and categories arrays are required',
  message_empty: 'Message must have content or attachments',
  pin_not_found: 'That message is not pinned',
  pin_limit_reached: 'There are already {{max}} pinned messages here',
  message_edit_not_author: 'You can only edit your own messages',
  message_delete_forbidden: 'You cannot delete this message',
  poke_target_no_access: 'That member cannot see this channel',
  paging_cursor_conflict: 'Use either before or after, not both',
  internal_error: 'Something went wrong on the server',
  // misc
  voice_disabled: 'Voice/video is not configured on this server',
  voice_connect_forbidden: 'Missing CONNECT permission',
  dm_call_in_progress: 'A call is already running in this conversation',
  dm_call_not_found: 'This call has already ended',
  file_not_found: 'File not found',
  // bots
  bot_name_invalid: 'Bot name must be {{min}}-{{max}} characters: lowercase letters, numbers and underscores',
  bot_account_required: 'Only a bot account can do this',
  command_not_found: 'This bot has no such command',
  bot_unavailable: 'The bot is not connected right now',
  interaction_not_found: 'Interaction not found',
  interaction_expired: 'This interaction has expired',
  interaction_responses_exceeded: 'The response limit for this interaction is reached',
  bot_limit_reached: 'You can have at most {{max}} bots',
  webhook_limit_reached: 'A channel can have at most {{max}} webhooks',
  bot_not_found: 'Bot not found',
  bots_native_only: 'Bots can only be managed from an account native to this instance',
  bots_no_friends: 'Cannot send friend requests to bots',
  bot_profile_owner_only: 'A bot\'s profile can only be changed by its owner',
  bot_token_limit_reached: 'A bot can have at most {{max}} tokens',
  bot_token_not_found: 'Token not found',
  bot_token_name_invalid: 'A token name is 1 to {{max}} characters',
  bot_token_in_use: 'This bot token is already connected from another process',
  bots_cannot_invoke_commands: 'Bots cannot invoke slash commands',
  bot_activity_invalid: 'A bot status needs a type (custom, playing, listening or watching) and a text of 1 to {{max}} characters',
  bot_permissions_invalid: 'Requested permissions must be a permission bitmask',
  bot_permissions_not_requested: 'The bot did not ask for some of these permissions',
  role_managed_by_bot: 'This role belongs to a bot: it goes with the bot and cannot be given to anyone else or deleted',
};

function fillPlaceholders(text: string, details: ErrorDetails | undefined): string {
  if (!details) return text;
  return text.replace(/\{\{(\w+)\}\}/g, (match, name: string) => {
    const value = details[name];
    return value === undefined ? match : String(value);
  });
}

/**
 * The English text for a code with its placeholders filled.
 *
 * For the rare response whose body is not the error contract (a
 * `{ available, reason }` availability check, a rejection that also carries
 * data) but still wants to name the code and its text.
 */
export function errorText(code: ErrorCode, details?: ErrorDetails): string {
  return fillPlaceholders(ERROR_MESSAGES[code], details);
}

/** The shared error contract: `{ error, code, statusCode, details? }`. */
export interface ErrorBody {
  error: string;
  code: ErrorCode;
  statusCode: number;
  details?: ErrorDetails;
}

/**
 * The body of an error response in the shared contract.
 *
 * For the places that cannot go through `sendError` because something else
 * sends the reply (the rate limiter's `errorResponseBuilder`) and still
 * want the code typed rather than spelled.
 */
export function errorBody(statusCode: number, code: ErrorCode, details?: ErrorDetails): ErrorBody {
  const body: ErrorBody = {
    error: fillPlaceholders(ERROR_MESSAGES[code], details),
    code,
    statusCode,
  };
  if (details) body.details = details;
  return body;
}

/**
 * Send an error response in the shared contract: `{ error, code, statusCode, details? }`.
 *
 * Use as `return sendError(reply, 400, 'username_required')`. The English
 * text comes from ERROR_MESSAGES so a route never invents wording, and the
 * code is what lets the client say it in the user's language.
 */
export function sendError(
  reply: FastifyReply,
  statusCode: number,
  code: ErrorCode,
  details?: ErrorDetails,
): FastifyReply {
  return reply.code(statusCode).send(errorBody(statusCode, code, details));
}
