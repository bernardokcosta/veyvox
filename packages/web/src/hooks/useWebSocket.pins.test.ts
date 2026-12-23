import { cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DmChannel, User } from '@veyvox/shared';
import { installSocketHarness, TestWebSocket } from '../test/socketHarness';

vi.mock('../audio/AudioManager', () => ({
  AudioManager: { getInstance: vi.fn().mockReturnValue({ setOutputDevice: vi.fn(), setVolume: vi.fn(), playSound: vi.fn(() => Promise.resolve(null)) }) },
}));

const { useWebSocket } = await import('./useWebSocket');
const { useSpaceStore } = await import('../stores/spaceStore');
const { useAuthStore } = await import('../stores/authStore');
const { hasUnseenPins, useChatStore } = await import('../stores/chatStore');

const user = (id: string) => ({ id, username: id, displayName: null, avatar: null, status: 'online', isAdmin: false, createdAt: 1 }) as User;
const dm: DmChannel = { id: 'dm', ownerId: null, createdAt: 1, name: null, icon: null, metadataUpdatedAt: 0, members: [user('me'), user('other')], lastMessage: null } as DmChannel;

/** The event of a pin, with its row shaped as the server builds it for a DM or a space channel. */
function pinned(channelId: string, isDm: boolean) {
  return {
    type: 'message_pinned', channelId, messageId: '100', pinnedById: 'other', createdAt: 50,
    systemMessage: {
      id: '900', ...(isDm ? { dmChannelId: channelId } : { channelId }), userId: 'other', type: 'system', replyToId: null, editedAt: null, createdAt: 50,
      content: JSON.stringify({ event: 'message_pinned', messageId: '100' }),
      user: user('other'), attachments: [], embeds: [], reactions: [],
    },
  };
}

let socket: TestWebSocket;
beforeEach(() => {
  installSocketHarness();
  useSpaceStore.getState().reset();
  useChatStore.getState().clearAllMessages();
  useAuthStore.setState({ user: user('me'), token: 'token' });
  for (const level of ['error', 'warn', 'log'] as const) vi.spyOn(console, level).mockImplementation(() => {});
  renderHook(() => useWebSocket());
  socket = TestWebSocket.all.at(-1)!;
  socket.open();
  socket.deliver({
    type: 'ready', user: user('me'), dmChannels: [dm], folders: [], spaceLayout: null, layoutUpdatedAt: null, voiceStates: {}, readStates: [], activeCalls: [], userActivities: {},
    spaces: [{ id: 's', name: 's', icon: null, ownerId: 'x', inviteCode: 'x', visibility: 'private', createdAt: 1, categories: [], members: [], myPermissions: '1',
      channels: [{ id: 'chat', spaceId: 's', name: 'chat', type: 'text', topic: null, position: 0, categoryId: null, createdAt: 1, myPermissions: '1' }] }],
  });
});
afterEach(() => { cleanup(); useAuthStore.setState({ user: null, token: null }); vi.unstubAllGlobals(); vi.restoreAllMocks(); });

describe('a message_pinned event', () => {
  it.each([['chat', false], ['dm', true]])('adds the notice to %s without an alert, an unread mark or a new preview', (channelId, isDm) => {
    socket.deliver(pinned(channelId, isDm));
    const chat = useChatStore.getState();
    expect(chat.messages.get(channelId)?.map((m) => m.id)).toEqual(['900']);
    expect(chat.pinnedByChannel.get(channelId)?.map((p) => p.messageId)).toEqual(['100']);
    expect(chat.realtimeMessageEvents).toEqual([]);
    expect(chat.unreadChannels.has(channelId)).toBe(false);
    expect(useSpaceStore.getState().dmChannels[0]?.lastMessage).toBeNull();
  });

  it('is ignored for a DM the user closed', () => {
    socket.deliver(pinned('closed-dm', true));
    expect(useChatStore.getState().messages.has('closed-dm')).toBe(false);
    expect(useChatStore.getState().pinnedByChannel.has('closed-dm')).toBe(false);
  });

  it('is seen here once another session says so', () => {
    useChatStore.setState({ pinsSeenAt: new Map([['dm', 0]]) });
    socket.deliver(pinned('dm', true));
    expect(hasUnseenPins(useChatStore.getState(), 'dm', 'me')).toBe(true);
    socket.deliver({ type: 'pins_ack', channelId: 'dm', seenAt: 50 });
    expect(hasUnseenPins(useChatStore.getState(), 'dm', 'me')).toBe(false);
  });
});
