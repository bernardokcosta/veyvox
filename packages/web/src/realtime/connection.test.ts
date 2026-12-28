import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ServerEvent } from '@veyvox/shared/src/protocol';
import { installSocketHarness, TestHeartbeatWorker, TestWebSocket } from '../test/socketHarness';
import { Connection } from './connection';

const READY = { type: 'ready', session: 'key' };
const TYPING = { type: 'typing', channelId: 'c', userId: 'u', username: 'alice' };

let owned: boolean;
let received: ServerEvent['type'][];
let current: Array<() => boolean>;
let refused: ReturnType<typeof vi.fn<() => void>>;
let connection: Connection;

const sockets = () => TestWebSocket.all;
const newest = () => sockets().at(-1)!;

function open(): TestWebSocket {
  newest().open();
  return newest();
}

/** Lets the server close the socket and waits for the next one. */
function reconnect(code = 1006): TestWebSocket {
  newest().fail(code);
  vi.advanceTimersByTime(30_000);
  return open();
}

beforeEach(() => {
  installSocketHarness();
  vi.useFakeTimers();
  owned = true;
  received = [];
  current = [];
  refused = vi.fn<() => void>();
  connection = new Connection({
    origin: 'https://example.com',
    token: 'token',
    isOwned: () => owned,
    onEvent: (event, isCurrent) => {
      received.push(event.type);
      current.push(isCurrent);
    },
    onRefused: refused,
  });
  connection.start();
});

afterEach(() => {
  connection.stop();
  vi.restoreAllMocks();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('a session', () => {
  it('starts with a sign-in that can be resumed', () => {
    const ws = open();
    expect(ws.url).toBe('wss://example.com/ws');
    expect(ws.sent).toEqual([{ type: 'auth', token: 'token', resumable: true }]);
  });

  it('goes on after a break from the last event that arrived', () => {
    const ws = open();
    ws.deliver(READY);
    ws.deliver(TYPING);
    ws.deliver({ type: 'error', message: 'No', code: 'forbidden' });
    ws.deliver({ type: 'pong' });

    const next = reconnect();
    expect(next.sent).toEqual([{ type: 'resume', token: 'token', session: 'key', seen: 2 }]);
    next.deliver({ type: 'resumed' });
    next.deliver(TYPING);

    expect(reconnect().sent).toEqual([{ type: 'resume', token: 'token', session: 'key', seen: 3 }]);
    expect(received).toEqual(['ready', 'typing', 'error', 'resumed', 'typing']);
  });

  it('counts an event it cannot read, because the server counts it too', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const ws = open();
    ws.deliver(READY);
    ws.onmessage?.({ data: '{broken' });
    ws.deliver({ type: 'of_the_future' });
    expect(reconnect().sent[0]).toMatchObject({ type: 'resume', seen: 2 });
  });

  it('counts an event whose handling fails', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    connection.stop();
    connection = new Connection({
      origin: 'https://example.com', token: 'token', isOwned: () => true, onRefused: refused,
      onEvent: () => { throw new Error('broken'); },
    });
    connection.start();
    const ws = open();
    ws.deliver(READY);
    ws.deliver(TYPING);
    expect(reconnect().sent[0]).toMatchObject({ seen: 1 });
  });

  it('starts counting again when the server begins a new one instead', () => {
    const ws = open();
    ws.deliver(READY);
    ws.deliver(TYPING);

    const next = reconnect();
    next.deliver({ type: 'ready', session: 'other' });
    expect(reconnect().sent[0]).toMatchObject({ type: 'resume', session: 'other', seen: 0 });
  });

  it('signs in again when the server gave nothing to resume', () => {
    open().deliver({ type: 'ready' });
    expect(reconnect().sent[0]).toMatchObject({ type: 'auth' });
  });

  it('stays current over a break and ends with the next one', () => {
    const ws = open();
    ws.deliver(READY);
    ws.deliver(TYPING);
    const next = reconnect();
    next.deliver({ type: 'resumed' });
    expect(current[1]!()).toBe(true);

    next.deliver(READY);
    expect(current[1]!()).toBe(false);
    expect(current.at(-1)!()).toBe(true);
    connection.stop();
    expect(current.at(-1)!()).toBe(false);
  });

  it('hears nothing from a socket that was replaced', () => {
    const old = open();
    old.deliver(READY);
    reconnect().deliver({ type: 'resumed' });
    old.deliver(TYPING);
    expect(received).toEqual(['ready', 'resumed']);
  });
});

describe('a refusal', () => {
  it('is reported when the token is not let in, and not for a refused event', () => {
    const ws = open();
    ws.deliver({ type: 'error', message: 'Unauthorized', code: 'unauthorized' });
    expect(refused).toHaveBeenCalledOnce();

    ws.deliver(READY);
    ws.deliver({ type: 'error', message: 'No', code: 'forbidden' });
    expect(refused).toHaveBeenCalledOnce();
  });
});

describe('coming back', () => {
  function delays(): number[] {
    const waited: number[] = [];
    const wait = vi.spyOn(globalThis, 'setTimeout');
    for (let i = 0; i < 8; i++) {
      wait.mockClear();
      newest().fail(1012);
      waited.push(wait.mock.calls.at(-1)![1]!);
      vi.advanceTimersByTime(30_000);
    }
    return waited;
  }

  it('waits longer each time, up to half a minute, while nobody answers', () => {
    vi.spyOn(Math, 'random').mockReturnValue(1);
    expect(delays()).toEqual([1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000, 30_000]);
  });

  it('spreads clients over the second half of the time', () => {
    vi.spyOn(Math, 'random').mockReturnValue(0);
    expect(delays().slice(0, 3)).toEqual([500, 1_000, 2_000]);
  });

  it('starts over once it is in, not once a socket opens', () => {
    vi.spyOn(Math, 'random').mockReturnValue(1);
    reconnect();
    reconnect();
    newest().fail();
    vi.advanceTimersByTime(3_999);
    expect(sockets()).toHaveLength(3);
    vi.advanceTimersByTime(1);
    expect(sockets()).toHaveLength(4);

    open().deliver(READY);
    newest().fail();
    vi.advanceTimersByTime(1_000);
    expect(sockets()).toHaveLength(5);
  });

  it('ends when it is stopped or the account is another one', () => {
    open().fail();
    owned = false;
    vi.advanceTimersByTime(60_000);
    expect(sockets()).toHaveLength(1);
    owned = true;
    connection.stop();
    window.dispatchEvent(new Event('online'));
    vi.advanceTimersByTime(60_000);
    expect(sockets()).toHaveLength(1);
  });
});

describe('pings', () => {
  const pings = (ws: TestWebSocket) => ws.sent.filter(event => event.type === 'ping');
  const tick = () => {
    vi.advanceTimersByTime(15_000);
    TestHeartbeatWorker.all.at(-1)!.tick();
  };

  it('say how far the client came', () => {
    const ws = open();
    ws.deliver(READY);
    ws.deliver(TYPING);
    tick();
    expect(pings(ws)).toEqual([{ type: 'ping', seen: 1 }]);
  });

  it('say nothing before the client is in', () => {
    const ws = open();
    tick();
    expect(pings(ws)).toEqual([{ type: 'ping' }]);
  });

  it('go one at a time, so that each fence waits for the pong of its own', () => {
    const ws = open();
    ws.deliver(READY);
    const first = vi.fn();
    const second = vi.fn();
    connection.fence(first);
    connection.fence(second);
    expect(pings(ws)).toHaveLength(1);

    ws.deliver({ type: 'pong' });
    expect(first).toHaveBeenCalledOnce();
    expect(second).not.toHaveBeenCalled();
    expect(pings(ws)).toHaveLength(2);

    ws.deliver({ type: 'pong' });
    expect(second).toHaveBeenCalledOnce();
    expect(pings(ws)).toHaveLength(2);
  });

  it('let go of what waits for one when the socket is gone', () => {
    open().deliver(READY);
    const done = vi.fn();
    connection.fence(done);
    newest().fail();
    expect(done).toHaveBeenCalledOnce();

    const late = vi.fn();
    connection.fence(late);
    expect(late).toHaveBeenCalledOnce();
  });
});

describe('sending', () => {
  it('says whether the event went out', () => {
    const event = { type: 'typing_start', channelId: 'c' } as const;
    expect(connection.send(event)).toBe(false);
    const ws = open();
    expect(connection.send(event)).toBe(true);
    expect(ws.sent.at(-1)).toEqual(event);
    ws.fail();
    expect(connection.send(event)).toBe(false);
  });
});
