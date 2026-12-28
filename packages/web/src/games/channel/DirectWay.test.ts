import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { DirectWay } from './DirectWay';
import type { GameDirectLinksOptions } from './GameDirectLinks';
import { MAX_FAST_BYTES } from './wire';

/** Who has a direct connection, and what was sent over it. */
const links = vi.hoisted(() => ({
  open: new Set<string>(),
  sent: [] as [string, number[]][],
  options: null as unknown as GameDirectLinksOptions,
  synced: [] as string[][],
}));
vi.mock('./GameDirectLinks', async (original) => ({
  ...await original<typeof import('./GameDirectLinks')>(),
  GameDirectLinks: class {
    constructor(options: GameDirectLinksOptions) { links.options = options; }
    sync(userIds: ReadonlySet<string>) { links.synced.push([...userIds]); }
    isOpen(userId: string) { return links.open.has(userId); }
    send(userId: string, packet: Uint8Array) {
      if (links.open.has(userId)) links.sent.push([userId, [...packet]]);
      return links.open.has(userId);
    }
    receive() {}
    close() {}
  },
}));

const PEERS = {
  type: 'host:realtime_peers', seat: 0,
  peers: [
    { userId: 'bob', displayName: 'Bob', avatarUrl: null, connected: true, seat: 1 },
    { userId: 'carol', displayName: 'Carol', avatarUrl: null, connected: true, seat: 2 },
    { userId: 'dave', displayName: 'Dave', avatarUrl: null, connected: false, seat: 3 },
  ],
};

let server: MessagePort;
let way: DirectWay;
let toServer: unknown[];
let toGame: unknown[];

/** Messages of ports arrive a little later. */
const settled = () => new Promise((resolve) => setTimeout(resolve, 20));

beforeEach(async () => {
  Object.assign(links, { open: new Set(['bob']), sent: [], synced: [] });
  toServer = [];
  toGame = [];
  const { port1, port2 } = new MessageChannel();
  server = port1;
  way = new DirectWay({ selfId: 'ana', server: port2, signal: vi.fn() });
  server.onmessage = ({ data }) => toServer.push(data);
  way.port.onmessage = ({ data }) => toGame.push(data);
  server.postMessage(PEERS);
  await settled();
});

afterEach(() => {
  way.close();
  server.close();
  way.port.close();
});

it('tells the game who is connected directly, and connects only to who is there', () => {
  expect(links.synced).toEqual([['bob', 'carol']]);
  expect(toGame).toEqual([{ ...PEERS, peers: [{ ...PEERS.peers[0], direct: true }, PEERS.peers[1], PEERS.peers[2]] }]);
});

it('sends what is fast directly to whoever can be reached, and to the others through the server', async () => {
  const message = { type: 'game:realtime_send', to: 'all', channel: 'fast', data: 'hi' };
  way.port.postMessage(message);
  await settled();

  expect(links.sent).toEqual([['bob', [1, 104, 105]]]);
  expect(toServer).toEqual([{ ...message, to: ['carol'] }]);
});

it('leaves to the server what is reliable, for the game itself, or too large', async () => {
  const messages = [
    { type: 'game:realtime_send', to: ['bob'], channel: 'reliable', data: 'x' },
    { type: 'game:realtime_send', to: 'game', channel: 'fast', data: 'x' },
    { type: 'game:realtime_send', to: ['bob'], channel: 'fast', data: 'x'.repeat(MAX_FAST_BYTES + 1000) },
  ];
  messages.forEach((message) => way.port.postMessage(message));
  await settled();

  expect(links.sent).toEqual([]);
  expect(toServer).toEqual(messages);
});

it('hands on what comes directly, but from nobody who is not in the room', async () => {
  links.options.onPacket('bob', new Uint8Array([1, 104, 105]));
  links.options.onPacket('bob', new Uint8Array([0, 7]));
  links.options.onPacket('mallory', new Uint8Array([1, 104]));
  await settled();

  const [text, bytes, ...more] = toGame.slice(1) as { from: string; data: string | ArrayBuffer }[];
  expect(text).toEqual({ type: 'host:realtime_message', from: 'bob', channel: 'fast', data: 'hi' });
  expect([...new Uint8Array(bytes!.data as ArrayBuffer)]).toEqual([7]);
  expect(more).toEqual([]);
});
