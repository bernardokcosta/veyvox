import { useEffect, useState } from 'react';
import type { ClientEvent, ServerEvent } from '@veyvox/shared/src/protocol';
import { api } from '../api/client';
import { getElectronAPI } from '../platform/platform';
import { fetchCurrentActivities } from '../platform/activityBridge';
import { receiveChannelPoke } from '../components/chat/channelPoke';
import { receiveSoundboardPlay } from '../audio/soundboardPlayback';
import { useGameStore } from '../stores/gameStore';
import { soundboardKey, useSoundboardStore } from '../stores/soundboardStore';
import { useChannelPokeStore } from '../stores/channelPokeStore';
import { useChannelViewersStore } from '../stores/channelViewersStore';
import { useEphemeralReplyStore } from '../stores/ephemeralReplyStore';
import { applySpaceMemberUpdate } from '../stores/spaceMemberUpdates';
import { useUnreadCountStore } from '../stores/unreadCountStore';
import { useSidebarDmStore } from '../stores/sidebarDmStore';
import { notifyFriendRequest } from '../utils/alerts';
import { useAuthStore } from '../stores/authStore';
import { getChannelKind, isDmChannel, useSpaceStore } from '../stores/spaceStore';
import { useChatStore } from '../stores/chatStore';
import { useVoiceStore } from '../stores/voiceStore';
import { useSocialStore } from '../stores/socialStore';
import { useSettingsStore } from '../stores/settingsStore';
import { useDeveloperModeStore } from '../stores/developerModeStore';
import { useActivityStore } from '../stores/activityStore';
import { useDiscoverStore } from '../stores/discoverStore';
import { useUIStore } from '../stores/uiStore';
import { useNotificationSettingsStore } from '../stores/notificationSettingsStore';
import { useBookmarkStore } from '../stores/bookmarkStore';
import { useJoinRequestStore } from '../stores/joinRequestStore';
import { notePendingReady } from '../stores/pendingMessageRehydrate';
import { usePendingMessageStore } from '../stores/pendingMessageStore';
import { Connection } from '../realtime/connection';
import { recordDiagnostic } from '../utils/diagnostics';
import { broadcastVoiceStatus, joinVoiceChannel } from '../utils/voice';
import { turnCameraOnInDmCall } from '../utils/voiceActions';
import { applySpaceVoiceState } from '../utils/voiceStateSync';
import { applyIncomingDmMessage } from '../utils/dmMessageRouting';
import { countNewMessage, forgetRecounts, recountAfterDelete, recountAfterEdit, recountMissed, recountSpace, recountUnread } from '../utils/unreadCounts';
import { describeErrorCode } from '../i18n/errors';
import { invalidateHomeInstanceInfo } from './useHomeInstanceInfo';
import { receiveMedia, seatLost, sessionReplaced } from '../voice/callSession';

/** The single connection of the signed-in account. */
let connection: Connection | null = null;

/** Direct calls that were ended here and whose end the server has not confirmed. */
const dmCancels = new Map<string, symbol>();

function publishDmCancels(): void {
  useVoiceStore.setState({ pendingDmCancels: new Set(dmCancels.keys()) });
}

/**
 * The server handles an end or a refusal and sends what follows from it before
 * the next event. A retry in this conversation waits for that.
 */
function fenceDmCancel(on: Connection, dmChannelId: string): void {
  const cancel = Symbol(dmChannelId);
  dmCancels.set(dmChannelId, cancel);
  publishDmCancels();
  on.fence(() => {
    // A later cancel of the same call waits for its own answer.
    if (dmCancels.get(dmChannelId) === cancel) {
      dmCancels.delete(dmChannelId);
      publishDmCancels();
    }
  });
}

/** Retire only this call's slots. A late DM event must not disconnect another room. */
export function teardownDmCall(dmChannelId: string): void {
  const voice = useVoiceStore.getState();
  if (voice.outgoingCall?.dmChannelId === dmChannelId) voice.abandonOutgoingCall(voice.outgoingCall);
  if (voice.incomingCall?.dmChannelId === dmChannelId) voice.setIncomingCall(null);
  if (voice.activeDmCall?.dmChannelId === dmChannelId) {
    voice.setActiveDmCall(null);
    if (!voice.currentVoiceChannelId) void voice.disconnectFn?.();
  }
}
export function dmCallEventIsOurs(event: { dmChannelId: string }): boolean {
  const voice = useVoiceStore.getState();
  return !!event.dmChannelId && [voice.incomingCall, voice.outgoingCall, voice.activeDmCall].some(call => call?.dmChannelId === event.dmChannelId);
}
export function acceptStopsRing(event: { dmChannelId: string; answeredByUserId: string }): boolean {
  return useVoiceStore.getState().incomingCall?.dmChannelId === event.dmChannelId && event.answeredByUserId === useAuthStore.getState().user?.id;
}

function handleEvent(event: ServerEvent, current: () => boolean): void {
  const spaces = useSpaceStore.getState(), chat = useChatStore.getState(), voice = useVoiceStore.getState();
  const auth = useAuthStore.getState(), social = useSocialStore.getState();
  switch (event.type) {
    case 'ready': {
      auth.setUser(event.user);
      const settings = useSettingsStore.getState();
      settings.setIsAdmin(event.user.isAdmin ?? false); void settings.fetchStreamingLimits(); void settings.fetchGifEnabled();
      settings.setUpdateAckUser(event.user.id); useDeveloperModeStore.getState().setEnabled(event.user.developerMode === true);
      if (event.user.isAdmin) void settings.fetchUpdateStatus();
      useChannelPokeStore.getState().setSupported(event.supportsPoke === true);
      // Who can see each channel may have changed while the socket was down.
      useChannelViewersStore.getState().invalidateAll();
      // Before the channels: naming them dispatches what waited for one.
      usePendingMessageStore.getState().setIdempotentSends(event.supportsSendKeys === true);
      spaces.populateFromReady(event.spaces, event.folders, event.dmChannels, event.spaceLayout, event.layoutUpdatedAt);
      notePendingReady(); void useNotificationSettingsStore.getState().load();
      if (spaces.currentSpaceId) void spaces.loadSpaceDetail(spaces.currentSpaceId);

      // A new session has not seen what happened before it: messages, also those held
      // for a detached window, may be missing, edited or deleted.
      useChatStore.setState({ messages: new Map(), hasMore: new Map(), detachedChannels: new Map() });
      if (chat.currentChannelId) void chat.loadMessages(chat.currentChannelId, true);
      // A text channel's board reloads with its new metadata (`usePinsPreload`).
      if (chat.currentChannelId && isDmChannel(chat.currentChannelId)) void chat.loadPins(chat.currentChannelId);
      useBookmarkStore.getState().resync();
      forgetRecounts();
      useUnreadCountStore.getState().hydrate(event.unreadCounts, event.unreadMentionCounts, useSpaceStore.getState().channelLastMessageIds);
      useSidebarDmStore.getState().hydrate(event.sidebarDms);
      if (event.readStates) chat.setReadStates(event.readStates, useSpaceStore.getState().channelLastMessageIds);
      const known = useSpaceStore.getState();
      const orphaned = new Set([...useChatStore.getState().unreadChannels].filter(id => !known.spaceChannelIndex.has(id) && !known.dmChannels.some(dm => dm.id === id)));
      chat.removeChannelStates(orphaned);

      voice.clearAllVoiceUsers();
      for (const [id, users] of Object.entries(event.voiceStates ?? {})) voice.setVoiceUsers(id, users);
      for (const [id, seconds] of Object.entries(event.voiceChannelElapsedSeconds ?? {})) voice.setVoiceChannelElapsedSeconds(id, seconds);
      useActivityStore.getState().initActivities(event.userActivities ?? {});
      if (event.user.showActivity !== undefined) useActivityStore.setState({ showActivity: event.user.showActivity });
      if (getElectronAPI()?.getCurrentActivities || getElectronAPI()?.getCurrentActivity) {
        void fetchCurrentActivities().then(activities => {
          if (!current()) return;
          if (activities.length) useActivityStore.getState().pushActivities(activities); else useActivityStore.getState().republish();
        }).catch(() => {});
      } else useActivityStore.getState().republish();

      useVoiceStore.setState({ voiceUserStates: new Map() });
      for (const [id, status] of Object.entries(event.voiceUserStates ?? {})) voice.setVoiceUserStatus(id, status);
      const spaceMutedUserIds = new Set<string>(), spaceDeafenedUserIds = new Set<string>(), permissionMutedUserIds = new Set<string>();
      for (const [id, status] of Object.entries(event.spaceVoiceStates ?? {})) {
        if (status.spaceMuted) spaceMutedUserIds.add(id);
        if (status.spaceDeafened) spaceDeafenedUserIds.add(id);
        if (status.permissionMuted) permissionMutedUserIds.add(id);
      }
      useVoiceStore.setState({ spaceMutedUserIds, spaceDeafenedUserIds, permissionMutedUserIds });

      useGameStore.getState().setSupported(event.supportsGames === true);
      const calls = event.activeCalls ?? [];
      // A 1-on-1 left with one member still runs: its countdown survives a reload.
      const waiting = new Map<string, number>();
      for (const call of calls) if (call.dmChannelId && call.waitingUntil) waiting.set(call.dmChannelId, call.waitingUntil);
      useVoiceStore.setState({ dmWaitingUntil: waiting });
      // Restoring a ring is not permission to auto-connect media after a reload.
      const ring = calls.find(call => call.state === 'ringing' && call.callerId !== event.user.id);
      if (ring) {
        const caller = event.dmChannels?.find(dm => dm.id === ring.dmChannelId)?.members.find(member => member.id === ring.callerId);
        voice.setIncomingCall({ dmChannelId: ring.dmChannelId, callerId: ring.callerId, callerName: caller?.displayName || caller?.username || ring.callerId });
      } else voice.setIncomingCall(null);
      if (voice.activeDmCall && !calls.some(call => call.dmChannelId === voice.activeDmCall?.dmChannelId)) {
        voice.setActiveDmCall(null); if (!voice.currentVoiceChannelId) void voice.disconnectFn?.();
      }
      if (voice.outgoingCall && !calls.some(call => call.dmChannelId === voice.outgoingCall?.dmChannelId)) voice.abandonOutgoingCall(voice.outgoingCall);
      // After the calls: one that ended meanwhile is not asked for again.
      sessionReplaced();
      void social.loadFriends(); void social.loadRequests();
      break;
    }
    case 'resumed': catchUp(); break;
    case 'channel_poke':
      spaces.upsertUserView(event.message.user); chat.addRealtimeMessage(event.message.channelId, event.message); receiveChannelPoke(event.message); break;
    case 'interaction_ephemeral': spaces.upsertUserView(event.reply.user); useEphemeralReplyStore.getState().add(event.reply); break;
    case 'channel_unread_count': useUnreadCountStore.getState().updateCounts(event.counts, event.mentionCounts); break;
    case 'message_created':
      spaces.upsertUserView(event.message.user); if (event.message.replyTo?.user) spaces.upsertUserView(event.message.replyTo.user);
      chat.addRealtimeMessage(event.message.channelId, event.message); countNewMessage(event.message.channelId, event.message);
      if (event.message.type !== 'system' && event.message.userId !== auth.user?.id && event.message.channelId !== chat.currentChannelId && !spaces.voiceChannelIds.has(event.message.channelId)) chat.markChannelUnread(event.message.channelId);
      break;
    case 'message_updated':
      spaces.upsertUserView(event.message.user); if (event.message.replyTo?.user) spaces.upsertUserView(event.message.replyTo.user);
      chat.updateMessage(event.message); recountAfterEdit(event.message.channelId, event.message); break;
    case 'message_deleted': chat.removeMessage(event.messageId, event.channelId); recountAfterDelete(event.channelId, event.messageId); break;
    case 'message_pinned':
      // A DM this user closed: a pin does not reopen it.
      if (getChannelKind(event.channelId) === 'unknown') break;
      spaces.upsertUserView(event.systemMessage.user);
      chat.addRealtimeMessage(event.channelId, event.systemMessage);
      chat.applyPinEvent({ id: `${event.channelId}:${event.messageId}`, channelId: event.channelId, messageId: event.messageId, pinnedById: event.pinnedById, createdAt: event.createdAt, message: null });
      void chat.loadPins(event.channelId); break;
    case 'pins_ack': chat.markPinsSeen(event.channelId, event.seenAt); break;
    case 'message_unpinned': chat.applyUnpinEvent(event.channelId, event.messageId); break;
    case 'typing': chat.setTyping(event.channelId, event.userId, event.username); break;
    case 'presence_update':
      if (event.status !== 'online' && event.status !== 'idle' && event.status !== 'dnd' && event.status !== 'offline') break;
      if (auth.user?.id === event.userId) auth.setUser({ ...auth.user, status: event.status });
      spaces.updateMemberPresence(event.userId, event.status); social.updateFriendPresence(event.userId, event.status);
      if (event.activities) useActivityStore.getState().setUserActivities(event.userId, event.activities);
      break;
    case 'user_updated':
      spaces.updateUserEverywhere(event.user); social.updateFriendProfile(event.user); chat.updateUserInMessages(event.user);
      if (auth.user?.id === event.user.id) {
        if (event.user.isDeleted) { auth.logout(); break; }
        auth.setUser(event.user); useSettingsStore.getState().setIsAdmin(event.user.isAdmin ?? false);
        if (event.user.developerMode !== undefined) useDeveloperModeStore.getState().setEnabled(event.user.developerMode);
      }
      if (event.user.isDeleted) {
        social.removeDeletedUser(event.user.id); useActivityStore.getState().clearUserActivities(event.user.id);
        useDiscoverStore.getState().removeDeletedUser(event.user.id); chat.clearTypingForDeletedUser(event.user.id);
      }
      break;
    case 'game_updated': useGameStore.getState().onWsGameUpdated(event.channelId, event.gameId, event.roomId, event.roomListChanged); break;
    case 'space_games_updated': useGameStore.getState().onWsSpaceGamesUpdated(event.spaceId); break;
    case 'soundboard_updated': {
      const store = useSoundboardStore.getState(); if (store.entries[soundboardKey(event.spaceId)]) void store.load(event.spaceId); break;
    }
    case 'soundboard_play': void receiveSoundboardPlay(event.channelId, event.spaceId, event.sound); break;
    case 'voice_state_update':
      if (event.action === 'join') {
        voice.addVoiceUser(event.channelId, event.userId); if (event.channelElapsedSeconds !== undefined) voice.setVoiceChannelElapsedSeconds(event.channelId, event.channelElapsedSeconds);
      } else if (voice.voiceUsers.get(event.channelId)?.includes(event.userId)) {
        voice.removeVoiceUser(event.channelId, event.userId); voice.clearVoiceUserStatus(event.userId);
        const leaveSpaceId = spaces.channelToSpaceMap.get(event.channelId);
        if (leaveSpaceId) voice.setPermissionMutedUser(leaveSpaceId, event.userId, false);
      }
      break;
    case 'voice_roster_move': voice.moveVoiceUser(event); break;
    case 'voice_status_update': voice.setVoiceUserStatus(event.userId, event); break;
    case 'space_voice_state': applySpaceVoiceState(event); break;
    case 'voice_space_muted':
      voice.setSpaceMutedUser(event.spaceId, event.userId, event.muted, event.botSeat ? event.channelId : undefined);
      if (event.userId === auth.user?.id) broadcastVoiceStatus(); break;
    case 'voice_permission_muted':
      voice.setPermissionMutedUser(event.spaceId, event.userId, event.muted, event.channelId);
      if (event.userId === auth.user?.id) broadcastVoiceStatus(); break;
    case 'voice_space_deafened':
      voice.setSpaceDeafenedUser(event.spaceId, event.userId, event.deafened, event.botSeat ? event.channelId : undefined);
      if (event.userId === auth.user?.id) broadcastVoiceStatus(); break;
    case 'voice_moved':
      if (event.userId === auth.user?.id && voice.currentVoiceChannelId === event.oldChannelId) {
        joinVoiceChannel(event.newChannelId, voice.connectFn ?? undefined, { isSeated: true });
      }
      break;
    case 'voice_disconnected':
      if (event.userId === auth.user?.id) seatLost(event.channelId, event.reason === 'displaced');
      break;
    case 'voice_media': receiveMedia(event); break;
    case 'member_joined':
      // The member list of a channel lists them only if they can see it.
      useChannelViewersStore.getState().invalidateSpace(event.spaceId);
      spaces.upsertUserView(event.member.user); spaces.addMember(event.spaceId, event.member);
      // Another manager may have accepted their request.
      useJoinRequestStore.getState().changed(event.spaceId); break;
    case 'member_left':
      // They left with another client, were removed, or the space is gone.
      if (event.userId === auth.user?.id) spaces.removeSpace(event.spaceId);
      else spaces.removeMember(event.spaceId, event.userId);
      break;
    case 'member_updated': if (event.spaceId === event.member.spaceId) applySpaceMemberUpdate(event.member); break;
    case 'member_banned': spaces.removeSpace(event.spaceId); break;
    case 'dm_message_created':
      spaces.upsertUserView(event.message.user); if (event.message.replyTo?.user) spaces.upsertUserView(event.message.replyTo.user);
      countNewMessage(event.message.dmChannelId, event.message);
      void applyIncomingDmMessage(event.message, current); break;
    case 'dm_message_updated':
      spaces.upsertUserView(event.message.user); if (event.message.replyTo?.user) spaces.upsertUserView(event.message.replyTo.user);
      chat.updateMessage(event.message); break;
    case 'dm_message_deleted': chat.removeMessage(event.messageId, event.dmChannelId); recountAfterDelete(event.dmChannelId, event.messageId); break;
    case 'embeds_resolved':
    case 'dm_embeds_resolved': {
      const channelId = event.type === 'embeds_resolved' ? event.channelId : event.dmChannelId;
      const message = chat.messages.get(channelId)?.find(row => row.id === event.messageId) ?? chat.detachedChannels.get(channelId)?.find(row => row.id === event.messageId);
      if (message) chat.updateMessage({ ...message, embeds: event.embeds }); break;
    }
    case 'dm_typing': chat.setTyping(event.dmChannelId, event.userId, event.username); break;
    case 'dm_typing_stop': chat.clearTyping(event.dmChannelId, event.userId); break;
    case 'reaction_added': chat.onReactionAdded(event.messageId, event.reaction); break;
    case 'reaction_removed': chat.onReactionRemoved(event.messageId, event.userId, event.emoji); break;
    case 'friend_request_received':
      if (event.request.user) spaces.upsertUserView(event.request.user); social.addIncomingRequest(event.request); notifyFriendRequest(event.request); break;
    case 'friend_request_sent':
      if (event.request.user) spaces.upsertUserView(event.request.user); social.addOutboundRequest(event.request); break;
    case 'friend_request_accepted':
      social.addFriendFromAccepted(event.friend, event.requestId); useDiscoverStore.getState().updateRelationship(event.friend.id, 'friends'); break;
    case 'friend_removed': social.removeFriendLocally(event.userId); useDiscoverStore.getState().updateRelationship(event.userId, 'none'); break;
    case 'friend_request_cancelled':
    case 'friend_request_declined':
      social.removeRequestById(event.requestId, event.userId); useDiscoverStore.getState().updateRelationship(event.userId, 'none'); break;
    case 'channel_ack': chat.onChannelAck(event.channelId, event.messageId); break;
    case 'mark_unread': chat.onMarkUnread(event.channelId, event.messageId); break;
    case 'dm_call_incoming':
      if (typeof event.dmChannelId === 'string' && event.dmChannelId) voice.setIncomingCall({ dmChannelId: event.dmChannelId, callerId: event.callerId, callerName: event.callerName }); break;
    case 'dm_call_accepted': {
      if (!dmCallEventIsOurs(event)) break;
      if (acceptStopsRing(event)) voice.setIncomingCall(null);
      const outgoing = voice.outgoingCall;
      if (outgoing?.dmChannelId === event.dmChannelId) {
        voice.setOutgoingCall(null);
        if (!voice.activeDmCall) {
          voice.setActiveDmCall({ dmChannelId: outgoing.dmChannelId });
          if (voice.connectFn) void voice.connectFn(outgoing.dmChannelId, true).then(() => current() && outgoing.withCamera ? turnCameraOnInDmCall(outgoing.dmChannelId) : undefined)
            .catch(error => console.error('[WS] DM call connect failed:', error));
        }
      }
      break;
    }
    case 'dm_call_rejected': teardownDmCall(event.dmChannelId); break;
    case 'dm_call_waiting': {
      const waiting = new Map(useVoiceStore.getState().dmWaitingUntil);
      if (event.endsAt === null) waiting.delete(event.dmChannelId);
      else waiting.set(event.dmChannelId, event.endsAt);
      useVoiceStore.setState({ dmWaitingUntil: waiting });
      break;
    }
    case 'dm_call_ended': {
      voice.setVoiceUsers(event.dmChannelId, []);
      const waiting = new Map(useVoiceStore.getState().dmWaitingUntil);
      if (waiting.delete(event.dmChannelId)) useVoiceStore.setState({ dmWaitingUntil: waiting });
      teardownDmCall(event.dmChannelId);
      break;
    }
    case 'dm_channel_created': spaces.upsertDmChannel(event.dmChannel); recountUnread([event.dmChannel.id]); break;
    case 'dm_channel_closed': spaces.removeDmChannel(event.dmChannelId); break;
    case 'dm_member_added': spaces.upsertUserView(event.user); spaces.addDmMember(event.dmChannelId, event.user); break;
    case 'dm_member_removed': spaces.removeDmMember(event.dmChannelId, event.userId); break;
    case 'dm_owner_updated': spaces.updateDmOwner(event.dmChannelId, event.newOwnerId); break;
    case 'dm_channel_updated': spaces.updateDmMetadata(event.dmChannelId, { name: event.name, icon: event.icon }); break;
    case 'channel_created':
    case 'channel_updated': {
      spaces.upsertChannel(event.channel, event.spaceId);
      useChannelViewersStore.getState().invalidateChannel(event.channel.id);
      // An admin changed the quality of the call this client is in: the live
      // microphone follows it (useCall).
      if (event.channel.id === useVoiceStore.getState().currentVoiceChannelId) {
        useVoiceStore.setState({ channelVoiceBitrateKbps: event.channel.voiceBitrateKbps ?? null });
      }
      break;
    }
    case 'channel_deleted': {
      spaces.removeChannel(event.channelId); useChannelViewersStore.getState().remove(event.channelId);
      if (chat.currentChannelId === event.channelId) chat.setCurrentChannel(null);
      const voiceUsers = new Map(voice.voiceUsers), voiceChannelElapsedSeconds = new Map(voice.voiceChannelElapsedSeconds);
      voiceUsers.delete(event.channelId); voiceChannelElapsedSeconds.delete(event.channelId); useVoiceStore.setState({ voiceUsers, voiceChannelElapsedSeconds });
      break;
    }
    case 'space_updated': spaces.setSpaces(spaces.spaces.map(space => space.id === event.space.id ? { ...space, ...event.space } : space)); break;
    case 'category_created':
    case 'category_updated':
      spaces.upsertCategory(event.category);
      // A category's overrides apply to every channel in it.
      if (event.type === 'category_updated') useChannelViewersStore.getState().invalidateSpace(event.category.spaceId);
      break;
    case 'category_deleted': spaces.removeCategory(event.categoryId, event.spaceId); break;
    case 'channel_layout_updated':
      spaces.applyChannelLayout(event.spaceId, event.channels, event.categories);
      // A channel that moves to another category takes that category's overrides.
      useChannelViewersStore.getState().invalidateSpace(event.spaceId); break;
    case 'notification_settings_updated':
      useNotificationSettingsStore.getState().apply(event.setting);
      if (event.setting.channelId === null) recountSpace(event.setting.spaceId);
      break;
    case 'bookmark_added': useBookmarkStore.getState().applyAdded(event.bookmark); break;
    case 'bookmark_removed': useBookmarkStore.getState().applyRemoved(event.kind, event.channelId, event.messageId); break;
    case 'sidebar_dms_updated': useSidebarDmStore.getState().hydrate(event.dmChannelIds); break;
    case 'space_layout_updated':
      if ((event.updatedAt ?? 0) >= spaces._layoutUpdatedAt) useSpaceStore.setState({ spaceLayout: event.layout, folders: event.folders, _layoutUpdatedAt: event.updatedAt ?? 0 }); break;
    case 'join_request_accepted': spaces.addSpaceFromReady(event.space); break;
    case 'instance_settings_updated': {
      invalidateHomeInstanceInfo(); const settings = useSettingsStore.getState();
      if (settings.instanceSettings) useSettingsStore.setState({ instanceSettings: { ...settings.instanceSettings, spaceCreationOpen: event.spaceCreationOpen } });
      if (!event.spaceCreationOpen && !auth.user?.isAdmin && !settings.isAdmin && useUIStore.getState().activeModal === 'createSpace') useUIStore.getState().closeModal(); break;
    }
    case 'space_access_changed':
      useChannelViewersStore.getState().invalidateSpace(event.spaceId);
      void refreshSpaceAccess(event.spaceId, current); break;
    case 'error':
      recordDiagnostic({ event: 'ws-error', subsystem: 'websocket', level: 'error', errorCode: event.code });
      console.error('WebSocket error:', event.message);
      if (event.dmChannelId) {
        if ((event.code === 'dm_call_not_found' || event.code === 'not_dm_member') && voice.activeDmCall?.dmChannelId === event.dmChannelId) teardownDmCall(event.dmChannelId);
        else if (voice.outgoingCall?.dmChannelId === event.dmChannelId) voice.abandonOutgoingCall(voice.outgoingCall);
      }
      if (event.code) useUIStore.getState().addToast(describeErrorCode(event.code, event.message, event.details), 'warning'); break;
    case 'join_request_received': useJoinRequestStore.getState().changed(event.request.spaceId); break;
    case 'join_request_declined': break;
  }
}

/**
 * The session went on over a break: the events that were missed follow. What
 * this client could not send or load meanwhile is made up for.
 */
function catchUp(): void {
  const { currentChannelId, messages, loadMessages } = useChatStore.getState();
  if (currentChannelId && !messages.has(currentChannelId)) void loadMessages(currentChannelId);
  const { currentSpaceId, loadedSpaceIds, loadSpaceDetail } = useSpaceStore.getState();
  if (currentSpaceId && !loadedSpaceIds.has(currentSpaceId)) void loadSpaceDetail(currentSpaceId);

  recountMissed();
  notePendingReady();
  useActivityStore.getState().republish();
  const voice = useVoiceStore.getState();
  if (voice.currentVoiceChannelId || voice.activeDmCall) broadcastVoiceStatus();
}

/** Re-evaluate access without flushing messages or flashing a loading skeleton. */
async function refreshSpaceAccess(spaceId: string, current: () => boolean): Promise<void> {
  const spaces = useSpaceStore.getState(); if (!spaces.spaces.some(space => space.id === spaceId)) return;
  const known = [...spaces.channelToSpaceMap].filter(([, id]) => id === spaceId).map(([id]) => id);
  const visible = await spaces.loadSpaceDetail(spaceId, { quiet: true }); if (!visible || !current()) return;
  const listed = new Set(visible.map(channel => channel.id));
  recountUnread([...listed].filter(id => !known.includes(id)));
  for (const id of known) if (!listed.has(id)) handleEvent({ type: 'channel_deleted', channelId: id, spaceId }, current);
}

/** Read signaling state without acquiring ownership of the connection. */
export function getWsConnected(): boolean {
  return connection?.isOpen ?? false;
}

/** False means not handed to an open socket: callers must not count it as sent. */
export function wsSend(event: Exclude<ClientEvent, { type: 'auth' | 'resume' | 'ping' }>): boolean {
  if (!connection?.send(event)) return false;
  if (event.type === 'dm_call_end' || event.type === 'dm_call_reject') fenceDmCancel(connection, event.dmChannelId);
  return true;
}

/** The top-level app owns the single current-server socket and its timers. */
export function useWebSocket() {
  const token = useAuthStore(state => state.token), revision = useAuthStore(state => state.sessionRevision);
  const [isConnected, setIsConnected] = useState(false);
  useEffect(() => {
    if (!token) { setIsConnected(false); return; }
    const { origin } = window.location;
    const conn: Connection = new Connection({
      origin,
      token,
      // A delayed callback belongs to exactly the sign-in that opened the connection.
      isOwned: () => {
        const auth = useAuthStore.getState();
        return connection === conn && auth.token === token && auth.sessionRevision === revision && window.location.origin === origin;
      },
      onEvent: handleEvent,
      // Whether the token is worth nothing any more, or the server only had trouble,
      // is what a request finds out: its 401 signs out.
      onRefused: () => { void api.users.me().catch(() => {}); },
    });
    connection?.stop();
    connection = conn;
    conn.start();
    const timer = setInterval(() => setIsConnected(getWsConnected()), 500);
    return () => {
      clearInterval(timer);
      conn.stop();
      if (connection === conn) connection = null;
    };
  }, [token, revision]);
  return { send: wsSend, isConnected };
}
