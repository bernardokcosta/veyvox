import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, renderHook } from '@testing-library/react';
import type { MessageWithUser, SpaceWithChannelsAndMembers } from '@veyvox/shared';
import { receiveMedia, seatLost, sessionReplaced } from '../voice/callSession';
vi.mock('../voice/callSession', () => ({ sessionReplaced: vi.fn(), receiveMedia: vi.fn(), seatLost: vi.fn() }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
import { useWebSocket } from './useWebSocket';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useChatStore } from '../stores/chatStore';
import { useVoiceStore } from '../stores/voiceStore';
import { useSocialStore } from '../stores/socialStore';
import { useSettingsStore } from '../stores/settingsStore';
import { useNotificationSettingsStore } from '../stores/notificationSettingsStore';
import { testUser as junoUser } from '../test/userFixtures';
import { wireDm } from '../test/dmWireShape';
import { installSocketHarness, TestWebSocket } from '../test/socketHarness';
const me = junoUser('me');
const cached = [{ id: '41', channelId: 'channel', userId: 'bob', content: 'hello' }] as MessageWithUser[];
const space: SpaceWithChannelsAndMembers = { id: 'space', name: 'Native', ownerId: 'owner', ownerTitle: null, icon: null, banner: null, avatarColor: null,
  inviteCode: null, description: null, visibility: 'private', createdAt: 1, channels: [{ id: 'channel', spaceId: 'space', name: 'general', type: 'text', topic: null,
    position: 0, categoryId: null, createdAt: 1 }], categories: [], members: [], roles: [], myPermissions: '0' };
const ready = () => ({ type: 'ready', session: 'key', user: me, spaces: [space], folders: [], dmChannels: [wireDm({ id: 'dm', createdAt: 1, members: [me] })],
  voiceStates: {}, voiceUserStates: {}, spaceVoiceStates: {}, userActivities: {}, readStates: [], activeCalls: [] });
beforeEach(() => {
  installSocketHarness(); vi.useFakeTimers(); useSpaceStore.getState().reset(); useAuthStore.setState({ token: 'native-token', user: me });
  useVoiceStore.setState(useVoiceStore.getInitialState()); vi.clearAllMocks();
  vi.spyOn(useChatStore.getState(), 'loadMessages').mockResolvedValue(true);
  vi.spyOn(useSpaceStore.getState(), 'loadSpaceDetail').mockResolvedValue(undefined);
  for (const name of ['loadFriends', 'loadRequests'] as const) vi.spyOn(useSocialStore.getState(), name).mockResolvedValue(undefined);
  for (const name of ['fetchStreamingLimits', 'fetchGifEnabled'] as const) vi.spyOn(useSettingsStore.getState(), name).mockResolvedValue(undefined);
  vi.spyOn(useNotificationSettingsStore.getState(), 'load').mockResolvedValue(undefined);
});
afterEach(() => { cleanup(); useAuthStore.setState({ token: null }); useChatStore.getState().clearAllMessages(); vi.restoreAllMocks(); vi.useRealTimers(); vi.unstubAllGlobals(); });
function open(): TestWebSocket { renderHook(() => useWebSocket()); const ws = TestWebSocket.all[0]!; act(() => ws.open()); return ws; }
/** The socket after a break. `before` runs between the two. */
function resumed(before: () => void, first = open()): TestWebSocket {
  first.deliver(ready()); before(); act(() => first.fail()); act(() => vi.advanceTimersByTime(1000));
  const next = TestWebSocket.all.at(-1)!; act(() => next.open()); return next;
}
function cache(channelId: string): void { useChatStore.setState({ currentChannelId: channelId, messages: new Map([[channelId, cached]]), hasMore: new Map([[channelId, false]]) }); }
describe.each(['dm', 'channel'])('native %s ready cache behavior', channelId => {
  it('refetches the message cache on the first ready which may have missed messages', () => {
    cache(channelId); if (channelId === 'channel') useSpaceStore.setState({ currentSpaceId: space.id });
    open().deliver(ready()); expect(useChatStore.getState().messages.get(channelId)).not.toBe(cached);
    expect(useChatStore.getState().loadMessages).toHaveBeenCalledExactlyOnceWith(channelId, true);
    if (channelId === 'channel') expect(useSpaceStore.getState().loadSpaceDetail).toHaveBeenCalledWith(space.id);
  });
  it('keeps messages and hasMore when the session goes on after a break', () => {
    const next = resumed(() => { cache(channelId); vi.mocked(useChatStore.getState().loadMessages).mockClear(); });
    next.deliver({ type: 'resumed' }); expect(useChatStore.getState().messages.get(channelId)).toBe(cached);
    expect(useChatStore.getState().hasMore.get(channelId)).toBe(false); expect(useChatStore.getState().loadMessages).not.toHaveBeenCalled();
  });
  it('drops messages held for a detached window, which may have been deleted meanwhile', () => {
    cache(channelId); useChatStore.setState({ detachedChannels: new Map([[channelId, cached]]) });
    open().deliver(ready()); expect(useChatStore.getState().detachedChannels.size).toBe(0);
  });
  it('reloads again on the replacement socket after a reconnect', () => {
    const first = open(); first.deliver(ready()); cache(channelId); vi.mocked(useChatStore.getState().loadMessages).mockClear();
    act(() => first.fail()); act(() => vi.advanceTimersByTime(1000)); const next = TestWebSocket.all.at(-1)!;
    act(() => next.open()); next.deliver(ready()); expect(useChatStore.getState().messages.get(channelId)).not.toBe(cached);
    expect(useChatStore.getState().loadMessages).toHaveBeenCalledExactlyOnceWith(channelId, true);
  });
});
describe('what a break left undone', () => {
  it('loads the open channel that could not be loaded meanwhile', () => {
    const next = resumed(() => { useChatStore.setState({ currentChannelId: 'dm', messages: new Map() }); vi.mocked(useChatStore.getState().loadMessages).mockClear(); });
    expect(useChatStore.getState().loadMessages).not.toHaveBeenCalled(); next.deliver({ type: 'resumed' });
    expect(useChatStore.getState().loadMessages).toHaveBeenCalledExactlyOnceWith('dm');
  });
});
describe('what the call hears of the socket', () => {
  it('is told that the session is a new one, after who sits where is known', () => {
    let seats: string[] | undefined;
    vi.mocked(sessionReplaced).mockImplementation(() => { seats = useVoiceStore.getState().voiceUsers.get('voice'); });
    const ws = open(); ws.deliver({ ...ready(), voiceStates: { voice: [me.id] } });
    expect(sessionReplaced).toHaveBeenCalledOnce(); expect(seats).toEqual([me.id]);
  });
  it('hears nothing of a break after which the session goes on, and the server hears what is switched on', () => {
    const next = resumed(() => { useVoiceStore.setState({ currentVoiceChannelId: 'voice', isCallConnected: true }); vi.mocked(sessionReplaced).mockClear(); }); next.deliver({ type: 'resumed' });
    expect(sessionReplaced).not.toHaveBeenCalled(); expect(next.sent.map(event => event.type)).toEqual(['resume', 'voice_status']);
  });
  it('gets the media events, and hears when this account lost its seat, displaced or not', () => {
    const ws = open(); ws.deliver(ready());
    const event = { type: 'voice_media', channelId: 'voice', event: 'track_removed', track: 't' };
    ws.deliver(event); expect(receiveMedia).toHaveBeenCalledWith(event);
    ws.deliver({ type: 'voice_disconnected', channelId: 'voice', userId: me.id, reason: 'displaced' });
    ws.deliver({ type: 'voice_disconnected', channelId: 'voice', userId: me.id });
    ws.deliver({ type: 'voice_disconnected', channelId: 'voice', userId: 'bob' });
    expect(vi.mocked(seatLost).mock.calls).toEqual([['voice', true], ['voice', false]]);
  });
});
