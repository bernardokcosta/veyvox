import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { VeyvoxGameBridgeHostMessage } from '@veyvox/shared/src/games';
import { ChannelSession, type NoAdmission } from './session';
import type { Admission, Transport, TransportEvents } from './transport';
import { readMessage, writeData, type Roster, type Way } from './wire';

const ADMISSION: Admission = { url: 'https://example.com:7777/t', certificate: '', relay: '/api/play', ticket: 't' };
const TWO: Roster = {
  seat: 0,
  players: [{ seat: 0, userId: 'me', connected: true }, { seat: 1, userId: 'bob', connected: true }],
};

class FakeConnection implements Transport {
  readonly sent: { message: Uint8Array; way: Way }[] = [];
  behind = false;
  isClosed = false;

  constructor(readonly events: TransportEvents) {}

  send(message: Uint8Array, way: Way): void {
    // Pings come by themselves; only the tests about them look.
    this.sent.push({ message, way });
  }

  isBehind(): boolean { return this.behind; }
  close(): void { this.isClosed = true; }

  roster(roster: Roster): void {
    const json = new TextEncoder().encode(JSON.stringify(roster));
    this.events.onMessage(Uint8Array.from([2, ...json]), 'reliable');
  }

  data(): { to: number; data: unknown; way: Way }[] {
    return this.sent.flatMap(({ message, way }) => {
      const read = readMessage(message);
      return read?.type === 'data' ? [{ to: read.from, data: read.data, way }] : [];
    });
  }
}

/** A session whose network is this test. */
function open(settings: { hasUdp?: boolean; admissions?: (Admission | NoAdmission)[] } = {}) {
  const posted: VeyvoxGameBridgeHostMessage[] = [];
  const connections: FakeConnection[] = [];
  const connect = async (_: Admission, events: TransportEvents) => {
    const connection = new FakeConnection(events);
    connections.push(connection);
    return connection;
  };
  const direct = vi.fn(settings.hasUdp === false ? () => Promise.reject(new Error('blocked')) : connect);
  const relayed = vi.fn(connect);
  const admissions = [...(settings.admissions ?? [])];
  const admit = vi.fn(async () => admissions.shift() ?? ADMISSION);
  const signals: [string, unknown][] = [];
  const session = new ChannelSession({
    post: (message) => posted.push(message),
    admit,
    onSignal: (from, signal) => signals.push([from, signal]),
    connectDirectly: direct,
    connectThroughServer: relayed,
  });
  const of = <T extends VeyvoxGameBridgeHostMessage['type']>(type: T) => (
    posted.filter((message): message is Extract<VeyvoxGameBridgeHostMessage, { type: T }> => message.type === type)
  );
  return { session, posted, connections, direct, relayed, admit, signals, of };
}

const settle = () => vi.advanceTimersByTimeAsync(0);

async function openWith(roster: Roster, settings?: Parameters<typeof open>[0]) {
  const all = open(settings);
  await settle();
  all.connections.at(-1)!.roster(roster);
  return { ...all, connection: all.connections.at(-1)! };
}

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

describe('the connection of a game', () => {
  it('is open once the server says who is there', async () => {
    const { of, connections } = open();
    await settle();
    expect(of('host:realtime_state').map(({ state }) => state)).toEqual(['reconnecting']);

    connections[0]!.roster(TWO);

    expect(of('host:realtime_state').at(-1)!.state).toBe('open');
    expect(of('host:realtime_peers').at(-1)).toMatchObject({ seat: 0, peers: [{ userId: 'bob', seat: 1, connected: true }] });
  });

  it('goes through the server where the network lets no UDP through, and stays there', async () => {
    const { direct, relayed, connections, of } = open({ hasUdp: false });
    await vi.advanceTimersByTimeAsync(300);
    expect(direct).toHaveBeenCalledTimes(1);
    expect(relayed).toHaveBeenCalledTimes(1);
    connections[0]!.roster(TWO);
    expect(of('host:realtime_state').at(-1)!.state).toBe('open');

    connections[0]!.events.onEnd();
    await vi.advanceTimersByTimeAsync(300);

    expect(direct).toHaveBeenCalledTimes(1);
    expect(relayed).toHaveBeenCalledTimes(2);
  });

  it('comes back by itself with a new ticket', async () => {
    const { connection, connections, admit, of } = await openWith(TWO);

    connection.events.onEnd();
    await settle();
    expect(of('host:realtime_state').at(-1)!.state).toBe('reconnecting');
    connections[1]!.roster(TWO);

    expect(admit).toHaveBeenCalledTimes(2);
    expect(of('host:realtime_state').at(-1)!.state).toBe('open');
  });

  it('asks again while the server is not ready, but not without a pause', async () => {
    const { admit, connections } = open({ admissions: ['later', 'later', 'later'] });

    await vi.advanceTimersByTimeAsync(200);
    expect(admit).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(5_000);

    expect(admit).toHaveBeenCalledTimes(4);
    expect(connections).toHaveLength(1);
  });

  it('ends when we may not be there any more', async () => {
    const { of, admit } = open({ admissions: ['not_permitted'] });
    await vi.advanceTimersByTimeAsync(5_000);

    expect(admit).toHaveBeenCalledTimes(1);
    expect(of('host:realtime_error').map(({ code }) => code)).toEqual(['not_permitted']);
    expect(of('host:realtime_state').at(-1)!.state).toBe('closed');
  });

  it('ends for good when the game closes it', async () => {
    const { session, connection, of, admit } = await openWith(TWO);

    session.close();
    connection.events.onEnd();
    await vi.advanceTimersByTimeAsync(5_000);

    expect(connection.isClosed).toBe(true);
    expect(of('host:realtime_state').at(-1)!.state).toBe('closed');
    expect(admit).toHaveBeenCalledTimes(1);
  });
});

describe('messages of a game', () => {
  const send = (to: string[] | 'all' | 'game', data: string | ArrayBuffer = 'x', channel: Way = 'fast') => (
    { type: 'game:realtime_send' as const, to, channel, data }
  );

  it('go to the people they are for', async () => {
    const three: Roster = { seat: 0, players: [...TWO.players, { seat: 5, userId: 'carol', connected: true }] };
    const { session, connection } = await openWith(three);

    session.send(send(['carol'], 'one', 'reliable'));
    session.send(send(['bob', 'carol'], 'two'));
    session.send(send('all', 'three'));

    expect(connection.data()).toEqual([
      { to: 5, data: 'one', way: 'reliable' },
      { to: 255, data: 'two', way: 'fast' },
      { to: 255, data: 'three', way: 'fast' },
    ]);
  });

  it('do not reach somebody who is not there', async () => {
    const { session, connection, of } = await openWith(TWO);

    session.send(send(['dave', 'bob']));
    session.send(send(['me']));

    expect(connection.data().map(({ to }) => to)).toEqual([1]);
    expect(of('host:realtime_error').map(({ code }) => code)).toEqual(['not_peer']);
  });

  it('reach the rules on the server only if there are some', async () => {
    const without = await openWith(TWO);
    without.session.send(send('game'));
    expect(without.connection.data()).toEqual([]);

    const { session, connection, of } = await openWith({ ...TWO, ticksPerSecond: 128 });
    session.send(send('game'));
    connection.events.onMessage(writeData(254, false, Uint8Array.of(9)), 'fast');

    expect(connection.data().map(({ to }) => to)).toEqual([254]);
    expect(of('host:realtime_peers').at(-1)!.ticksPerSecond).toBe(128);
    expect(of('host:realtime_message')).toMatchObject([{ from: 'game', channel: 'fast' }]);
  });

  it('come with whoever sent them and the way they took', async () => {
    const { connection, of } = await openWith(TWO);

    connection.events.onMessage(writeData(1, true, new TextEncoder().encode('hi')), 'reliable');
    connection.events.onMessage(writeData(9, true, new TextEncoder().encode('nobody')), 'fast');

    expect(of('host:realtime_message')).toEqual([{ type: 'host:realtime_message', from: 'bob', channel: 'reliable', data: 'hi' }]);
  });

  it('have limits', async () => {
    const { session, connection, of } = await openWith(TWO);

    session.send(send('all', new ArrayBuffer(1_201)));
    session.send(send('all', new ArrayBuffer(1_200)));
    session.send(send('all', new ArrayBuffer(16 * 1024 + 1), 'reliable'));
    for (let count = 0; count < 450; count += 1) {
      session.send(send('all'));
    }

    expect(of('host:realtime_error').map(({ code }) => code)).toEqual(['too_large', 'rate_limited']);
    expect(connection.data()).toHaveLength(400);
  });

  it('are refused while away only if they had to arrive', async () => {
    const { session, connection, of } = await openWith(TWO);
    connection.events.onEnd();

    session.send(send('all', 'x', 'fast'));
    expect(of('host:realtime_error')).toEqual([]);
    session.send(send('all', 'x', 'reliable'));

    expect(of('host:realtime_error').map(({ code }) => code)).toEqual(['closed']);
  });
});

describe('what a game learns about the network', () => {
  it('is how long a message takes and how many get lost', async () => {
    const { connection, of } = await openWith(TWO);

    for (let step = 0; step < 16; step += 1) {
      const before = connection.sent.length;
      await vi.advanceTimersByTimeAsync(230);
      const isLost = step % 4 === 0;
      await vi.advanceTimersByTimeAsync(20);
      const ping = connection.sent.slice(before).at(-1)!.message;
      await vi.advanceTimersByTimeAsync(0);
      if (!isLost) {
        setTimeout(() => connection.events.onMessage(Uint8Array.from([...ping, ...new Uint8Array(8)]), 'fast'), 40);
      }
    }
    await vi.advanceTimersByTimeAsync(1_000);

    const { rttMs, lossPercent } = of('host:realtime_state').at(-1)!;
    expect(rttMs).toBe(40);
    expect(lossPercent).toBeGreaterThan(15);
    expect(lossPercent).toBeLessThan(45);
  });

  it('is that messages wait, once that lasts', async () => {
    const { connection, of } = await openWith(TWO);
    const isCongested = () => of('host:realtime_state').at(-1)!.congested;

    connection.behind = true;
    await vi.advanceTimersByTimeAsync(30);
    expect(isCongested()).toBe(false);
    await vi.advanceTimersByTimeAsync(60);
    expect(isCongested()).toBe(true);

    connection.behind = false;
    await vi.advanceTimersByTimeAsync(30);
    expect(isCongested()).toBe(false);
  });

  it('is who the others are, also when the names come later', async () => {
    const { session, of } = await openWith(TWO);

    session.setPeople({ bob: { displayName: 'Bob', avatarUrl: 'b.webp' } });

    expect(of('host:realtime_peers').at(-1)!.peers[0]).toMatchObject({ displayName: 'Bob', avatarUrl: 'b.webp' });
  });

  it('is everything again when it asks again', async () => {
    const { session, posted } = await openWith(TWO);
    const before = posted.length;

    session.repeat();

    expect(posted.slice(before).map(({ type }) => type)).toEqual(['host:realtime_state', 'host:realtime_peers']);
  });
});
