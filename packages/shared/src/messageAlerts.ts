import type { ChannelNotificationPolicy, UserStatus } from './types.js';
import { OWNER_MENTION_ID, splitMentions } from './mentions.js';

// The rule that decides whether a message, a friend request or a call alerts
// its reader. Shared, so the sound and the notification of an open client and
// the server's Web Push always agree (docs/systems/sounds.md, "Which messages
// alert"; docs/systems/push.md).

/** Whether `content` mentions any of `userIds` with a `<@id>` token outside code. */
export function contentMentionsAny(content: string, userIds: ReadonlySet<string>): boolean {
  return splitMentions(content).some((part) => part.kind === 'user' && userIds.has(part.userId));
}

/** What a message mentions, as the reader needs it to decide whether it mentions them. */
export interface MessageMentionInput {
  /** The reader's id on the instance that issued the channel. */
  myId: string | undefined;
  /** The reader's role ids in the channel's space on that instance; absent for a DM or an unread roster. */
  myRoleIds?: readonly string[];
  /** Whether the reader owns the channel's space, so the owner group mention (`OWNER_MENTION_ID`) is theirs. */
  ownsSpace?: boolean;
  content: string | null;
  /**
   * The mass mention fields the instance hosting the space stamped on the
   * message (`Message.mentionEveryone`, `Message.mentionRoleIds`). Mass
   * mentions are read from these alone, never from the text: that instance
   * stamps only what it let an author with MENTION_EVERYONE send, and an
   * instance from before the permission stamps nothing.
   */
  mentionEveryone?: boolean;
  mentionRoleIds?: readonly string[];
}

/** How a message mentions its reader. Each is false when it does not. */
export interface MessageMentions {
  /** A `<@id>` token for the reader's id, outside code. */
  direct: boolean;
  /** A stamped `@everyone` or `@here`. */
  everyone: boolean;
  /** A stamped role the reader holds, or the owner group when they own the space. */
  role: boolean;
}

/**
 * How a message mentions the reader: the rule the alert below and the
 * message highlight (`Message.tsx`) share. Documented in
 * docs/systems/sounds.md ("Which messages alert").
 */
export function messageMentions(input: MessageMentionInput): MessageMentions {
  const direct = !!input.content && !!input.myId && contentMentionsAny(input.content, new Set([input.myId]));
  const everyone = input.mentionEveryone === true;
  const stamped = input.mentionRoleIds ?? [];
  const role = stamped.some((id) => (input.myRoleIds ?? []).includes(id) || (id === OWNER_MENTION_ID && input.ownsSpace === true));
  return { direct, everyone, role };
}

/** Which mentions a space's setting holds back: its two suppress switches. */
export type MentionSuppression = Partial<Pick<ChannelNotificationPolicy, 'suppressEveryone' | 'suppressRoles'>>;

/**
 * Whether a message mentions the reader in a way they did not suppress. The
 * alert rule at level `mentions` and the mention count of a space's badge
 * (websocket.md, "Unread messages"). Mutes and levels decide what alerts, not
 * what waits, so they do not change the count.
 */
export function mentionReaches(input: MessageMentionInput, suppression: MentionSuppression): boolean {
  const m = messageMentions(input);
  return m.direct
    || (m.everyone && suppression.suppressEveryone !== true)
    || (m.role && suppression.suppressRoles !== true);
}

/** Whether a message mentions the reader in any way: what the highlight shows. */
export function mentionsReader(input: MessageMentionInput): boolean {
  const m = messageMentions(input);
  return m.direct || m.everyone || m.role;
}

/**
 * The rule that decides whether a freshly-arrived chat message alerts the user.
 * Pure; the caller answers who wrote it, which id is the user's in that
 * channel and what the channel's notification settings are (see
 * `messageAlertsUser` in the web client's utils/alerts.ts, which both outputs of the
 * `message` alert kind go through, and push/triggers.ts on the server). Documented in docs/systems/sounds.md ("Which
 * messages alert").
 *
 * Rule:
 *   - Never for a message the user wrote (`authoredBySelf`).
 *   - Always for a DM. Notification settings belong to spaces and channels
 *     and do not reach DMs.
 *   - For a space channel, by its notification policy:
 *     - muted (its own mute or its space's): never, mentions included;
 *     - `nothing`: never, mentions included;
 *     - `all`: every message;
 *     - `mentions`: a message that mentions the user (`messageMentions`):
 *       directly, by a stamped `@everyone` / `@here` unless the space's
 *       `suppressEveryone` is on, or by a stamped role they hold unless
 *       `suppressRoles` is on. The switches never hold back a direct mention.
 *       With `allChannels`, every message: only the in-app cue passes it,
 *       since the "Play sound for every message" preference is a sound
 *       setting and does not widen the OS notification. It widens `mentions`
 *       only, so it never overrides a channel the user set to `nothing` or
 *       muted.
 */
export interface MessageAlertInput extends MessageMentionInput {
  authoredBySelf: boolean;
  isDmChannel: boolean;
  allChannels: boolean;
  /** The channel's resolved settings (`resolveChannelNotificationPolicy`); not read for a DM. */
  notification: Pick<ChannelNotificationPolicy, 'level' | 'muted'> & MentionSuppression;
}

export function isMessageAlert(input: MessageAlertInput): boolean {
  if (input.authoredBySelf) return false;
  if (input.isDmChannel) return true;
  if (input.notification.muted) return false;
  switch (input.notification.level) {
    case 'nothing':
      return false;
    case 'all':
      return true;
    case 'mentions':
      return input.allChannels || mentionReaches(input, input.notification);
  }
}

/**
 * Attention-seeking alerts. Each kind covers all of its outputs: the in-app
 * cue, the OS notification of an open client and the server's Web Push.
 *
 * - `message`: `message.ogg` and the new-message OS notification.
 * - `incoming_call`: the `call_ringing.ogg` loop and the "is calling you" OS
 *   notification.
 * - `friend_request`: a notification. It has no sound.
 *
 * Cues that answer the user's own action (mute, deafen, camera, join/leave,
 * watch/stop watching, the outgoing `call_calling` loop) and the unread badge
 * are not alerts and never pass through this gate.
 */
export type AlertKind = 'message' | 'incoming_call' | 'friend_request';

/**
 * The Do Not Disturb rule, in one place. `selfStatus` is the user's chosen
 * status as `selectMyChosenStatus` reads it (activity-presence.md, "What clients must keep"),
 * never another user's presence.
 *
 * Do Not Disturb suppresses every alert kind. An unknown status (no user
 * loaded yet) does not suppress: the gate only withholds what the user asked
 * to withhold.
 */
export function isAlertAllowed(kind: AlertKind, selfStatus: UserStatus | null | undefined): boolean {
  switch (kind) {
    case 'message':
    case 'incoming_call':
    case 'friend_request':
      return selfStatus !== 'dnd';
  }
}

/** Message text as a notification shows it: without Markdown marks. */
export function withoutMarkdownMarks(text: string): string {
  return text.replace(/[*_~`>#\-[\]]/g, '');
}
