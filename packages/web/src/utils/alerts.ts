import type { ChosenUserStatus, FriendRequest } from '@veyvox/shared';
import i18n from '../i18n';
import { selectMyChosenStatus, useAuthStore } from '../stores/authStore';
import type { RealtimeMessageEvent } from '../stores/chatStore';
import { isDmChannel, selectMyRoleIdsInChannel, selectOwnsChannelSpace, useSpaceStore } from '../stores/spaceStore';
import { AudioManager } from '../audio/AudioManager';
import { sendNotification, type AlertOptions } from '../platform/notifications';
import { deviceNotificationsOn } from '../stores/deviceNotificationStore';
import type { AndroidAlertKind } from '../platform/androidHost';
import { isAlertAllowed, isMessageAlert, mentionsReader, type AlertKind, type MessageMentionInput } from '@veyvox/shared/src/messageAlerts';
import { getSfxVolume } from './sfx';
import { getChannelNotificationPolicy } from '../hooks/useNotificationSettings';
import { hasWindowAttention, isChannelInView } from './windowAttention';

/**
 * The only way the client raises an alert (see `AlertKind`). Both outputs, the
 * in-app cue and the OS notification, go through `alertsAllowed`, so a new
 * alert site cannot forget the Do Not Disturb rule and the rule cannot drift
 * between the sound and the notification. Documented in
 * docs/systems/sounds.md ("Do Not Disturb").
 */

const ALERT_SOUNDS: Record<AlertKind, string | null> = {
  message: 'message',
  incoming_call: 'call_ringing',
  friend_request: null,
};

/**
 * The user's chosen status, from the account that owns it. Which account that
 * is, and why no other instance's view of the user counts, is stated in
 * activity-presence.md ("The client's copy of the user's own status").
 */
export function getSelfStatus(): ChosenUserStatus | null {
  return selectMyChosenStatus(useAuthStore.getState());
}

/** Read at alert time, so a status change applies to the next alert without re-subscribing. */
export function alertsAllowed(kind: AlertKind): boolean {
  return isAlertAllowed(kind, getSelfStatus());
}

/** Never read (DMs alert whatever a policy says); keeps the filter's input total. */
const DM_POLICY = { level: 'all', muted: false } as const;

/**
 * Whether a message that just arrived is a `message` alert: the one predicate
 * behind both of that kind's outputs, `message.ogg` (SoundController) and the
 * OS notification (NotificationController). Do Not Disturb is applied after
 * it, by `playAlertSound` and `showAlertNotification`.
 *
 * Who wrote it is `isMe` of its author as the channel's instance issued the
 * row. A mention of the user is `<@id>` with the id that instance gave them
 * (`getMyUserIdForOrigin`): on a remote instance's channel that is not the
 * home account's id.
 *
 * The channel is the event's `channelId`, the id `addRealtimeMessage` filed the
 * message under, which is authoritative for space and DM messages alike.
 *
 * A message in a channel the user is looking at (`isChannelInView`: its
 * message list is on screen and the window has their attention) never
 * alerts, whatever the rule below says: they see it arrive. DMs, mentions
 * and the every-message preference included.
 *
 * A space channel's notification settings (level and mute, inherited from
 * its space) are read here, at alert time, from the instance that hosts the
 * space (`getChannelNotificationPolicy`), so the sound and the notification
 * follow the same settings and a mute that just ended applies at once.
 *
 * `everyMessage` is the "Play sound for every message" preference. Only the
 * sound passes it; it widens a channel on `mentions` and never one the user
 * set to `nothing` or muted.
 */
export function messageAlertsUser(
  event: RealtimeMessageEvent,
  options: { everyMessage?: boolean } = {},
): boolean {
  if (!event.channelId) return false;
  // The user sees it arrive: a client fact, not part of the message rule.
  if (isChannelInView(event.channelId)) return false;
  const isDm = isDmChannel(event.channelId);
  const mentions = mentionInput(event);
  return isMessageAlert({
    ...mentions,
    authoredBySelf: event.message.userId === mentions.myId,
    isDmChannel: isDm,
    allChannels: options.everyMessage === true,
    notification: isDm ? DM_POLICY : getChannelNotificationPolicy(event.channelId),
  });
}

/** What a message mentions, for the rules that ask whether it is the user. */
export function mentionInput(event: RealtimeMessageEvent): MessageMentionInput {
  return {
    myId: useAuthStore.getState().user?.id,
    myRoleIds: selectMyRoleIdsInChannel(useSpaceStore.getState(), event.channelId),
    ownsSpace: selectOwnsChannelSpace(useSpaceStore.getState(), event.channelId),
    content: event.message.content,
    mentionEveryone: event.message.mentionEveryone,
    mentionRoleIds: event.message.mentionRoleIds,
  };
}

/** What a message that alerts the user is, for the Android notification categories. */
export function messageAlertCategory(event: RealtimeMessageEvent): AndroidAlertKind {
  if (isDmChannel(event.channelId)) return 'dm';
  return mentionsReader(mentionInput(event)) ? 'mention' : 'channel';
}

/**
 * Plays the cue for an alert kind at the SFX volume. Resolves to null when the
 * gate withholds it, the same value `AudioManager.playSound` resolves to when a
 * cue cannot play, so looping callers need no extra branch.
 */
export function playAlertSound(
  kind: AlertKind,
  options: { loop?: boolean; signal?: AbortSignal } = {},
): Promise<AudioBufferSourceNode | null> {
  const sound = ALERT_SOUNDS[kind];
  if (!sound || !alertsAllowed(kind)) return Promise.resolve(null);
  return AudioManager.getInstance().playSound(sound, {
    loop: options.loop === true,
    volume: getSfxVolume(),
    ...(options.signal ? { signal: options.signal } : {}),
  });
}

/** Raises the OS notification for an alert kind, unless the gate withholds it or this device shows none. */
export function showAlertNotification(
  kind: AlertKind,
  title: string,
  body: string,
  options?: AlertOptions,
): void {
  if (!alertsAllowed(kind) || !deviceNotificationsOn()) return;
  sendNotification(title, body, options);
}

/** Someone asks to be friends. The badge on the home button shows it either way. */
export function notifyFriendRequest({ user }: FriendRequest): void {
  if (!user || hasWindowAttention()) return;
  showAlertNotification(
    'friend_request',
    i18n.t('social:notification.requestTitle'),
    i18n.t('social:notification.requestBody', { name: user.displayName || user.username }),
    { kind: 'friend_request', userId: user.id, own: true },
  );
}
