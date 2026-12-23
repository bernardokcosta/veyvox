import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const socket = vi.hoisted(() => ({ up: true }));
vi.mock('../hooks/useWebSocket', () => ({ getWsConnected: () => socket.up }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({ releaseInputStream: vi.fn() }) } }));

import { cancelVoiceAutoRejoin, REJOIN_DELAYS_MS, REJOIN_POLL_MS, REJOIN_WINDOW_MS, startVoiceAutoRejoin } from './voiceAutoRejoin';
import { hasVoiceSession, useVoiceStore } from '../stores/voiceStore';
import { useAuthStore } from '../stores/authStore';

const FIRST = REJOIN_DELAYS_MS[0];
const connect = vi.fn();
const voice = () => useVoiceStore.getState();
const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);
/** What `ready` does to the roster of a new socket. */
function ready(rooms: Record<string, string[]>): void {
  socket.up = true;
  voice().clearAllVoiceUsers();
  for (const [id, users] of Object.entries(rooms)) voice().setVoiceUsers(id, users);
}

beforeEach(() => {
  vi.useFakeTimers();
  socket.up = true;
  connect.mockReset().mockResolvedValue(undefined);
  useAuthStore.setState({ user: { id: 'me' } as never });
  useVoiceStore.setState({
    ...useVoiceStore.getInitialState(),
    currentVoiceChannelId: 'room', connectionError: 'network_disconnect', voiceUsers: new Map([['room', ['me', 'friend']]]),
  });
});
afterEach(() => { cancelVoiceAutoRejoin(); vi.useRealTimers(); vi.restoreAllMocks(); });

describe('automatic rejoin', () => {
  it('tries after each pause, then stops and leaves Retry to the user', async () => {
    startVoiceAutoRejoin('room', false, connect);
    expect(hasVoiceSession(voice())).toBe(true);
    for (const [index, delay] of REJOIN_DELAYS_MS.entries()) {
      await pass(delay - 1);
      expect(connect).toHaveBeenCalledTimes(index);
      await pass(1);
      expect(connect).toHaveBeenCalledTimes(index + 1);
    }
    expect(connect).toHaveBeenLastCalledWith('room', false, { keepIntent: true, auto: true });
    await pass(600_000);
    expect(connect).toHaveBeenCalledTimes(REJOIN_DELAYS_MS.length);
    expect(voice().voiceRejoinPending).toBe(false);
    expect(hasVoiceSession(voice())).toBe(false);
    expect(voice().currentVoiceChannelId).toBe('room');
  });

  it('stops once connected', async () => {
    connect.mockImplementation(async () => { useVoiceStore.setState({ isLiveKitConnected: true }); });
    startVoiceAutoRejoin('room', false, connect);
    await pass(600_000);
    expect(connect).toHaveBeenCalledOnce();
    expect(voice().voiceRejoinPending).toBe(false);
  });

  it.each<[string, () => void]>([
    ['the user leaves', () => voice().leaveVoice()],
    ['the server ends the session', () => voice().handleForceDisconnect()],
    ['the account signs out', () => voice().resetSession()],
    ['another channel is joined', () => useVoiceStore.setState({ currentVoiceChannelId: 'other' })],
    ['a DM call starts', () => useVoiceStore.setState({ activeDmCall: { dmChannelId: 'dm' } as never })],
    ['the user calls someone', () => useVoiceStore.setState({ outgoingCall: { dmChannelId: 'dm', withCamera: false } as never })],
  ])('is cancelled when %s', async (_name, act) => {
    startVoiceAutoRejoin('room', false, connect);
    act();
    expect(voice().voiceRejoinPending).toBe(false);
    window.dispatchEvent(new Event('online'));
    await pass(600_000);
    expect(connect).not.toHaveBeenCalled();
  });

  it('is cancelled during an attempt too', async () => {
    let fail!: () => void;
    connect.mockImplementation(() => new Promise<void>((resolve) => { fail = resolve; }));
    startVoiceAutoRejoin('room', false, connect);
    await pass(FIRST);
    voice().leaveVoice();
    fail();
    await pass(600_000);
    expect(connect).toHaveBeenCalledOnce();
  });

  it('rejoins a DM call, until that call ends', async () => {
    useVoiceStore.setState({ currentVoiceChannelId: null, activeDmCall: { dmChannelId: 'dm' } as never, voiceUsers: new Map([['dm', ['me']]]) });
    startVoiceAutoRejoin('dm', true, connect);
    await pass(FIRST);
    expect(connect).toHaveBeenCalledExactlyOnceWith('dm', true, { keepIntent: true, auto: true });
    useVoiceStore.setState({ activeDmCall: null });
    await pass(600_000);
    expect(connect).toHaveBeenCalledOnce();
  });

  it('runs one attempt at a time and tries at once when the network returns', async () => {
    let finish!: () => void;
    connect.mockImplementation(() => new Promise<void>((resolve) => { finish = resolve; }));
    startVoiceAutoRejoin('room', false, connect);
    window.dispatchEvent(new Event('online'));
    expect(connect).toHaveBeenCalledOnce();
    window.dispatchEvent(new Event('online'));
    document.dispatchEvent(new Event('visibilitychange'));
    await pass(60_000);
    expect(connect).toHaveBeenCalledOnce();
    finish();
    await pass(REJOIN_DELAYS_MS[1]);
    expect(connect).toHaveBeenCalledTimes(2);
  });

  it('does not open the microphone long after the drop', async () => {
    socket.up = false;
    startVoiceAutoRejoin('room', false, connect);
    vi.setSystemTime(Date.now() + REJOIN_WINDOW_MS + 1);
    ready({});
    await pass(600_000);
    expect(connect).not.toHaveBeenCalled();
    expect(voice().voiceRejoinPending).toBe(false);
  });
});

describe('the same account on another device', () => {
  it('waits for the roster of the new socket before it decides', async () => {
    socket.up = false;
    startVoiceAutoRejoin('room', false, connect);
    await pass(10_000);
    socket.up = true; // open, `ready` not in yet
    await pass(10_000);
    expect(connect).not.toHaveBeenCalled();
    ready({ room: ['friend'] });
    await pass(REJOIN_POLL_MS);
    expect(connect).toHaveBeenCalledOnce();
  });

  it('gives up when the user is in another call there', async () => {
    socket.up = false;
    startVoiceAutoRejoin('room', false, connect);
    await pass(FIRST);
    ready({ elsewhere: ['me'] });
    await pass(600_000);
    expect(connect).not.toHaveBeenCalled();
    expect(voice().voiceRejoinPending).toBe(false);
  });

  it('does not take a seat it cannot tell is its own, and rejoins once that expires', async () => {
    startVoiceAutoRejoin('room', false, connect);
    ready({ room: ['me', 'friend'] }); // a new socket the poll never saw go down
    await pass(60_000);
    expect(connect).not.toHaveBeenCalled();
    voice().setVoiceUsers('room', ['friend']);
    await pass(REJOIN_POLL_MS);
    expect(connect).toHaveBeenCalledOnce();
  });
});
