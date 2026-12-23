import { StrictMode } from 'react';
import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { getActiveRoom } from './useLiveKit';
vi.mock('./useLiveKit', () => ({ getActiveRoom: vi.fn(() => null) }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
import { useWebSocket } from './useWebSocket';
import { useAuthStore } from '../stores/authStore';
import { useNotificationSettingsStore } from '../stores/notificationSettingsStore';
import { useSettingsStore } from '../stores/settingsStore';
import { useSocialStore } from '../stores/socialStore';
import { useVoiceStore } from '../stores/voiceStore';
import { testUser } from '../test/userFixtures';
import { installSocketHarness, TestHeartbeatWorker, TestWebSocket } from '../test/socketHarness';

/** A socket that looks open on a network that is gone, and what brings it back. */

const me = testUser('me');
const ready = () => ({ type: 'ready', user: me, spaces: [], folders: [], dmChannels: [], voiceStates: {}, voiceUserStates: {},
  spaceVoiceStates: {}, userActivities: {}, readStates: [], activeCalls: [] });
const active = () => TestWebSocket.all.filter((ws) => ws.readyState < TestWebSocket.CLOSING);
const pings = (ws: TestWebSocket) => ws.sent.filter((event) => event.type === 'ping').length;
let visibility: DocumentVisibilityState = 'visible';

beforeEach(() => {
  installSocketHarness(); vi.useFakeTimers();
  visibility = 'visible';
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility);
  useVoiceStore.setState(useVoiceStore.getInitialState());
  vi.mocked(getActiveRoom).mockReturnValue(null);
  useAuthStore.setState({ token: 'native-token', user: me });
  for (const name of ['loadFriends', 'loadRequests'] as const) vi.spyOn(useSocialStore.getState(), name).mockResolvedValue(undefined);
  for (const name of ['fetchStreamingLimits', 'fetchGifEnabled'] as const) vi.spyOn(useSettingsStore.getState(), name).mockResolvedValue(undefined);
  vi.spyOn(useNotificationSettingsStore.getState(), 'load').mockResolvedValue(undefined);
});
afterEach(() => { cleanup(); useAuthStore.setState({ token: null }); vi.restoreAllMocks(); vi.useRealTimers(); vi.unstubAllGlobals(); });

function connected(options?: { wrapper: typeof StrictMode }): TestWebSocket {
  renderHook(() => useWebSocket(), options);
  const ws = active()[0]!;
  act(() => { ws.open(); ws.deliver(ready()); });
  return ws;
}
const wait = (ms: number) => act(() => { vi.advanceTimersByTime(ms); });
const heartbeat = () => { wait(15_000); act(() => TestHeartbeatWorker.all.at(-1)!.tick()); };
const show = () => act(() => { visibility = 'visible'; document.dispatchEvent(new Event('visibilitychange')); });
const comeOnline = () => act(() => { window.dispatchEvent(new Event('online')); });

describe('the heartbeat', () => {
  it('replaces a socket silent for three ticks with exactly one other, which outlives the old one', () => {
    const dead = connected({ wrapper: StrictMode });
    heartbeat(); heartbeat();
    expect(active()).toEqual([dead]);
    heartbeat();
    expect(active()).toHaveLength(1);
    const next = active()[0]!;
    expect(next).not.toBe(dead);
    act(() => { next.open(); next.deliver(ready()); dead.fail(); });
    wait(60_000);
    expect(active()).toEqual([next]);
  });

  it('keeps a socket that answers, and one whose page only stalled', () => {
    const ws = connected();
    for (let i = 0; i < 5; i++) { heartbeat(); act(() => ws.deliver({ type: 'pong' })); }
    wait(120_000);
    act(() => { for (let i = 0; i < 8; i++) TestHeartbeatWorker.all.at(-1)!.tick(); });
    expect(active()).toEqual([ws]);
  });
});

describe('a network change', () => {
  it('replaces a socket that does not answer in five seconds and reclaims the voice session once', () => {
    const dead = connected();
    useVoiceStore.setState({ currentVoiceChannelId: 'voice', voiceConnectionStatus: 'connected' });
    vi.mocked(getActiveRoom).mockReturnValue({ state: 'connected' } as never);
    comeOnline(); comeOnline();
    expect(pings(dead)).toBe(1);
    wait(5_000);
    const [next, ...others] = active();
    expect(others).toEqual([]);
    expect(next).not.toBe(dead);
    act(() => { next!.open(); next!.deliver(ready()); });
    const joins = TestWebSocket.all.flatMap((ws) => ws.sent.filter((event) => event.type === 'voice_join'));
    expect(joins).toEqual([{ type: 'voice_join', channelId: 'voice' }]);
  });

  it('keeps a socket that answers', () => {
    const ws = connected();
    comeOnline(); act(() => ws.deliver({ type: 'pong' })); wait(5_000);
    expect(active()).toEqual([ws]);
  });

  it('connects at once instead of waiting for the backoff', () => {
    const first = connected();
    act(() => first.fail());
    for (let i = 0; i < 5; i++) { wait(30_000); act(() => active()[0]?.fail()); }
    expect(active()).toEqual([]);
    comeOnline();
    expect(active()).toHaveLength(1);
    wait(60_000);
    expect(active()).toHaveLength(1);
  });

  it('notices Android moving from Wi-Fi to mobile data, and not a new speed estimate', () => {
    const connection = Object.assign(new EventTarget(), { type: 'wifi' });
    Object.defineProperty(navigator, 'connection', { value: connection, configurable: true });
    const ws = connected();
    act(() => { connection.dispatchEvent(new Event('change')); });
    expect(pings(ws)).toBe(0);
    act(() => { connection.type = 'cellular'; connection.dispatchEvent(new Event('change')); });
    expect(pings(ws)).toBe(1);
    Reflect.deleteProperty(navigator, 'connection');
  });
});

describe('the page coming back to the screen', () => {
  it('asks a socket with no recent traffic, and leaves a busy one alone', () => {
    const ws = connected();
    show();
    expect(pings(ws)).toBe(0);
    wait(21_000); show();
    expect(pings(ws)).toBe(1);
    wait(5_000);
    expect(active()[0]).not.toBe(ws);
  });

  it('does nothing after a sign-out', () => {
    connected();
    wait(21_000); show();
    act(() => useAuthStore.setState({ token: null }));
    wait(60_000); show(); comeOnline();
    expect(active()).toEqual([]);
  });
});
