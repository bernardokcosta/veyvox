import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MessageWithUser, SpaceWithChannelsAndMembers } from '@veyvox/shared';
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
import { useWebSocket } from './useWebSocket';
import { api } from '../api/client';
import { useAuthStore } from '../stores/authStore';
import { useBookmarkStore } from '../stores/bookmarkStore';
import { useChatStore } from '../stores/chatStore';
import { useNotificationSettingsStore } from '../stores/notificationSettingsStore';
import { useSettingsStore } from '../stores/settingsStore';
import { useSocialStore } from '../stores/socialStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUnreadCountStore } from '../stores/unreadCountStore';
import { wireDm } from '../test/dmWireShape';
import { installSocketHarness, TestWebSocket } from '../test/socketHarness';
import { testUser } from '../test/userFixtures';

const me = testUser('me');
const bob = testUser('bob');

const space: SpaceWithChannelsAndMembers = {
  id: 'space', name: 'Space', ownerId: 'bob', ownerTitle: null, icon: null, banner: null, avatarColor: null, inviteCode: null,
  description: null, visibility: 'private', createdAt: 1, categories: [], roles: [], myPermissions: '0',
  members: [{ spaceId: 'space', userId: 'me', nickname: null, joinedAt: 1, user: me, roles: [] }],
  channels: [{ id: 'channel', spaceId: 'space', name: 'general', type: 'text', topic: null, position: 0, categoryId: null, createdAt: 1, lastMessageId: '10' }],
};
const ready = {
  type: 'ready', session: 'key', user: me, spaces: [space], folders: [], dmChannels: [wireDm({ id: 'dm', createdAt: 1, members: [me, bob] })],
  readStates: [{ channelId: 'channel', lastReadMessageId: '9' }], unreadCounts: { channel: 1, dm: 0 }, unreadMentionCounts: { channel: 0 },
  activeCalls: [], voiceStates: {}, voiceUserStates: {}, spaceVoiceStates: {}, userActivities: {},
};
const message = (id: string, content: string, more: object = {}): MessageWithUser => ({
  id, channelId: 'channel', userId: 'bob', user: bob, content, type: 'user', replyToId: null, editedAt: null, createdAt: 1,
  attachments: [], embeds: [], reactions: [], ...more,
});

let ws: TestWebSocket;
const deliver = (event: object) => act(() => ws.deliver(event));
const counts = () => useUnreadCountStore.getState().counts;
const mentions = () => useUnreadCountStore.getState().mentions;
/** What the client asked to be counted, after waiting for it to ask. */
function asked(): unknown[] {
  vi.advanceTimersByTime(1_000);
  return ws.sent.filter(event => event.type === 'unread_count').map(event => event.channelIds);
}

beforeEach(() => {
  installSocketHarness();
  vi.useFakeTimers();
  useSpaceStore.getState().reset();
  useAuthStore.setState({ token: 'token', user: me });
  vi.spyOn(useChatStore.getState(), 'loadMessages').mockResolvedValue(true);
  vi.spyOn(useSpaceStore.getState(), 'loadSpaceDetail').mockResolvedValue(undefined);
  vi.spyOn(useBookmarkStore.getState(), 'resync').mockReturnValue(undefined);
  vi.spyOn(useSettingsStore.getState(), 'fetchStreamingLimits').mockResolvedValue(undefined);
  vi.spyOn(useSettingsStore.getState(), 'fetchGifEnabled').mockResolvedValue(undefined);
  vi.spyOn(useNotificationSettingsStore.getState(), 'load').mockResolvedValue(undefined);
  vi.spyOn(useSocialStore.getState(), 'loadFriends').mockResolvedValue(undefined);
  vi.spyOn(useSocialStore.getState(), 'loadRequests').mockResolvedValue(undefined);
  vi.spyOn(api.users, 'me').mockResolvedValue(me);
  renderHook(() => useWebSocket());
  ws = TestWebSocket.all[0]!;
  act(() => ws.open());
  deliver(ready);
});

afterEach(() => {
  cleanup();
  useAuthStore.setState({ token: null });
  useChatStore.getState().clearAllMessages();
  useUnreadCountStore.getState().reset();
  vi.restoreAllMocks();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('a message that arrives', () => {
  it('counts, and as a mention only if it mentions the user', () => {
    deliver({ type: 'message_created', message: message('11', 'hello') });
    deliver({ type: 'message_created', message: message('12', 'hello <@me>') });
    expect(counts().channel).toBe(3);
    expect(mentions().channel).toBe(1);
    expect(asked()).toEqual([]);
  });

  it('counts in a direct conversation, never as a mention', () => {
    deliver({ type: 'dm_message_created', message: message('12', 'hello <@me>', { channelId: 'dm', dmChannelId: 'dm' }) });
    expect(counts().dm).toBe(1);
    expect(mentions().dm).toBeUndefined();
  });

  it('does not count when it was in the first counts, is the own one or only a note', () => {
    deliver({ type: 'message_created', message: message('10', 'hello') });
    deliver({ type: 'message_created', message: message('11', 'hello', { userId: 'me', user: me }) });
    deliver({ type: 'message_created', message: message('12', '{}', { type: 'system' }) });
    expect(counts().channel).toBe(1);
  });
});

describe('what the client cannot count', () => {
  it('is asked once for several deleted messages, and only about unread ones', () => {
    deliver({ type: 'message_deleted', channelId: 'channel', messageId: '8' });
    expect(asked()).toEqual([]);
    deliver({ type: 'message_deleted', channelId: 'channel', messageId: '10' });
    deliver({ type: 'message_deleted', channelId: 'channel', messageId: '11' });
    expect(asked()).toEqual([['channel']]);
  });

  it('is asked after an edit that may mention the user', () => {
    deliver({ type: 'message_updated', message: message('10', 'plain') });
    expect(asked()).toEqual([]);
    deliver({ type: 'message_updated', message: message('10', 'hi <@me>') });
    expect(asked()).toEqual([['channel']]);
  });

  it('is asked when the space suppresses other mentions and when a conversation opens again', () => {
    const setting = { spaceId: 'space', channelId: null, level: null, muted: false, mutedUntil: null, suppressEveryone: true, suppressRoles: false, updatedAt: 5 };
    deliver({ type: 'notification_settings_updated', setting });
    deliver({ type: 'dm_channel_created', dmChannel: wireDm({ id: 'dm2', createdAt: 1, members: [me, bob] }) });
    expect(asked()).toEqual([['channel', 'dm2']]);
  });

  it('is asked after the break if the connection was gone', () => {
    deliver({ type: 'message_deleted', channelId: 'channel', messageId: '10' });
    act(() => ws.fail());
    vi.advanceTimersByTime(1_000);
    ws = TestWebSocket.all.at(-1)!;
    act(() => ws.open());
    deliver({ type: 'resumed' });
    expect(asked()).toEqual([['channel']]);
  });
});

describe('leaving a space', () => {
  it('takes it out of the list, also when it was deleted', () => {
    deliver({ type: 'member_left', spaceId: 'space', userId: 'me' });
    expect(useSpaceStore.getState().spaces).toEqual([]);
    expect(useSpaceStore.getState().channelToSpaceMap.size).toBe(0);
  });
});
