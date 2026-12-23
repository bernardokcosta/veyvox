import { cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { User } from '@veyvox/shared';
import { installSocketHarness, TestWebSocket } from '../test/socketHarness';

vi.mock('../audio/AudioManager', () => ({
  AudioManager: { getInstance: vi.fn().mockReturnValue({ setOutputDevice: vi.fn(), setVolume: vi.fn(), playSound: vi.fn(() => Promise.resolve(null)) }) },
}));

const { useWebSocket } = await import('./useWebSocket');
const { useAuthStore } = await import('../stores/authStore');
const { useJoinRequestStore } = await import('../stores/joinRequestStore');

const user = (id: string) => ({ id, username: id, displayName: null, avatar: null, status: 'online', isAdmin: false, createdAt: 1 }) as User;
let socket: TestWebSocket;
beforeEach(() => {
  installSocketHarness();
  useJoinRequestStore.setState({ revisions: {} });
  useAuthStore.setState({ user: user('me'), token: 'token' });
  for (const level of ['error', 'warn', 'log'] as const) vi.spyOn(console, level).mockImplementation(() => {});
  renderHook(() => useWebSocket());
  socket = TestWebSocket.all.at(-1)!;
  socket.open();
  socket.deliver({ type: 'ready', user: user('me'), dmChannels: [], folders: [], spaceLayout: null, layoutUpdatedAt: null, voiceStates: {}, readStates: [], activeCalls: [], userActivities: {}, spaces: [] });
});
afterEach(() => { cleanup(); useAuthStore.setState({ user: null, token: null }); vi.unstubAllGlobals(); vi.restoreAllMocks(); });

it('marks the space of a received join request, and of a member who joined', () => {
  const request = { id: 'r', spaceId: 'a', userId: 'other', message: null, status: 'pending', decidedBy: null, createdAt: 1, decidedAt: null };
  socket.deliver({ type: 'join_request_received', request });
  expect(useJoinRequestStore.getState().revisions).toEqual({ a: 1 });
  socket.deliver({ type: 'member_joined', spaceId: 'b', member: { spaceId: 'b', userId: 'other', nickname: null, joinedAt: 1, roles: [], user: user('other') } });
  expect(useJoinRequestStore.getState().revisions).toEqual({ a: 1, b: 1 });
});
