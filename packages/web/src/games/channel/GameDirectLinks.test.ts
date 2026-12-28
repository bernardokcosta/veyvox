import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { GameDirectLinks, readDirectSignal, type DirectSignal } from './GameDirectLinks';

/** Two connections that exchanged descriptions are joined, unless the network between them blocks it. */
let blocked = false;
let connections: FakeConnection[] = [];

class FakeChannel {
  readyState = 'connecting';
  bufferedAmount = 0;
  peer: FakeChannel | null = null;
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: ArrayBuffer }) => void) | null = null;
  constructor(readonly options: unknown) {}
  send(packet: Uint8Array<ArrayBuffer>) {
    const data = packet.slice().buffer;
    if (!blocked) queueMicrotask(() => this.peer?.onmessage?.({ data }));
  }
}

class FakeConnection {
  channel!: FakeChannel;
  connectionState = 'new';
  localDescription: { sdp: string } | null = null;
  onicecandidate: ((event: { candidate: { toJSON: () => RTCIceCandidateInit } }) => void) | null = null;
  candidates: RTCIceCandidateInit[] = [];
  constructor(readonly configuration: RTCConfiguration) { connections.push(this); }
  createDataChannel(_: string, options: unknown) {
    return (this.channel = new FakeChannel(options));
  }
  async setLocalDescription() {
    this.localDescription = { sdp: String(connections.indexOf(this)) };
    this.onicecandidate?.({ candidate: { toJSON: () => ({ candidate: 'mine', sdpMid: '0', sdpMLineIndex: 0 }) } });
  }
  async setRemoteDescription({ type, sdp }: { type: string; sdp: string }) {
    const other = connections[Number(sdp)]!;
    if (type !== 'answer' || blocked) return;
    this.channel.peer = other.channel;
    other.channel.peer = this.channel;
    for (const { channel } of [this, other]) { channel.readyState = 'open'; channel.onopen?.(); }
  }
  async addIceCandidate(candidate: RTCIceCandidateInit) { this.candidates.push(candidate); }
  close() { this.connectionState = 'closed'; this.channel.readyState = 'closed'; }
}

let clients: Map<string, { links: GameDirectLinks; packets: number[][]; changes: number; said: DirectSignal[] }>;

function join(id: string) {
  const client = { packets: [] as number[][], changes: 0, said: [] as DirectSignal[] } as ReturnType<typeof clients.get> & object;
  client.links = new GameDirectLinks({
    selfId: id,
    iceServers: () => [{ urls: 'stun:example' }],
    signal: (to, signal) => {
      client.said.push(signal);
      queueMicrotask(() => clients.get(to)?.links.receive(id, readDirectSignal(JSON.parse(JSON.stringify(signal)))!));
    },
    onPacket: (_, packet) => { client.packets.push([...packet]); },
    onChange: () => { client.changes++; },
  });
  clients.set(id, client);
  return client;
}

const wait = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
const packet = Uint8Array.of(0, 7);

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'performance'] });
  vi.stubGlobal('RTCPeerConnection', FakeConnection);
  blocked = false;
  connections = [];
  clients = new Map();
});

afterEach(() => {
  for (const { links } of clients.values()) links.close();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

it('connects two people once, whoever comes first, with a channel that never waits for a lost packet', async () => {
  const bia = join('bia');
  bia.links.sync(new Set(['ana']));
  await wait(700);
  const ana = join('ana');
  ana.links.sync(new Set(['bia']));
  await wait(300);
  expect(connections).toHaveLength(2);
  expect(connections[0]!.channel.options).toMatchObject({ negotiated: true, ordered: false, maxRetransmits: 0 });
  expect(connections.every(({ candidates }) => candidates.length === 1)).toBe(true);
  expect([ana.links.isOpen('bia'), bia.links.isOpen('ana')]).toEqual([true, true]);
  expect(bia.links.send('ana', packet)).toBe(true);
  await wait();
  expect(ana.packets).toEqual([[0, 7]]);
  await wait(30_000);
  expect([ana.changes, bia.changes, connections.length]).toEqual([1, 1, 2]);
});

it('gives no address to a client that never says it knows how', async () => {
  const ana = join('ana');
  ana.links.sync(new Set(['old']));
  await wait(120_000);
  expect(connections).toHaveLength(0);
  expect(ana.links.send('old', packet)).toBe(false);
  expect(ana.said.every(({ type }) => type === 'ready')).toBe(true);
  // Asked again now and then, in case it was lost.
  expect(ana.said.length).toBeLessThan(7);
});

it('uses the call where no direct way opens, and tries again with growing waits', async () => {
  blocked = true;
  const [ana, bia] = [join('ana'), join('bia')];
  ana.links.sync(new Set(['bia']));
  bia.links.sync(new Set(['ana']));
  await wait(60_000);
  expect(ana.links.send('bia', packet)).toBe(false);
  expect(connections.length).toBeGreaterThan(4);
  expect(connections.length).toBeLessThan(10);
  expect(connections.slice(0, -2).every(({ connectionState }) => connectionState === 'closed')).toBe(true);
  blocked = false;
  await wait(75_000);
  expect(ana.links.isOpen('bia')).toBe(true);
});

it('goes back to the call when the link goes silent, and returns when it is heard again', async () => {
  const [ana, bia] = [join('ana'), join('bia')];
  ana.links.sync(new Set(['bia']));
  bia.links.sync(new Set(['ana']));
  await wait(300);
  blocked = true;
  await wait(2_000);
  expect([ana.links.send('bia', packet), bia.links.send('ana', packet)]).toEqual([false, false]);
  blocked = false;
  await wait(600);
  expect([ana.links.isOpen('bia'), bia.links.isOpen('ana'), connections.length]).toEqual([true, true, 2]);
});

it('drops a packet that would wait behind others', async () => {
  const [ana, bia] = [join('ana'), join('bia')];
  ana.links.sync(new Set(['bia']));
  bia.links.sync(new Set(['ana']));
  await wait(300);
  connections[0]!.channel.bufferedAmount = 5_000;
  expect(ana.links.send('bia', packet)).toBe(true);
  await wait();
  expect(bia.packets).toEqual([]);
});

it('connects again to someone who opened the game again, and closes everything with them and with itself', async () => {
  const [ana, bia] = [join('ana'), join('bia')];
  ana.links.sync(new Set(['bia']));
  bia.links.sync(new Set(['ana']));
  await wait(2_000);
  bia.links.close();
  const again = join('bia');
  again.links.sync(new Set(['ana']));
  await wait(1_500);
  expect([ana.links.isOpen('bia'), again.links.isOpen('ana')]).toEqual([true, true]);
  ana.links.sync(new Set());
  expect(ana.links.isOpen('bia')).toBe(false);
  again.links.close();
  expect(connections.every(({ connectionState }) => connectionState === 'closed')).toBe(true);
});

it('opens at most one connection a second for someone who keeps asking', async () => {
  const bia = join('bia');
  bia.links.sync(new Set(['ana']));
  for (let i = 0; i < 200; i++) bia.links.receive('ana', { type: 'offer', attempt: `a${i}`, sdp: '0' });
  expect(connections).toHaveLength(1);
  const ana = join('ana');
  ana.links.sync(new Set(['zoe']));
  for (let i = 0; i < 200; i++) ana.links.receive('zoe', { type: 'ready', session: `s${i}`, heard: null });
  expect(connections).toHaveLength(2);
});

it('refuses what is not a signal', () => {
  for (const bad of [
    null, 'x', {}, { type: 'ready' }, { type: 'ready', session: 'x'.repeat(65) }, { type: 'offer', sdp: 'v=0' },
    { type: 'offer', attempt: 'a', sdp: 'x'.repeat(12_001) }, { type: 'candidate', attempt: 'a', candidate: 'x' },
    { type: 'candidate', attempt: 'a', candidate: { candidate: 'x'.repeat(1_001) } }, { type: 'bye', attempt: 'a' },
  ]) expect(readDirectSignal(bad)).toBeNull();
});

it('leaves the game on the call where WebRTC is turned off', async () => {
  vi.stubGlobal('RTCPeerConnection', class { constructor() { throw new Error('off'); } });
  const [ana, bia] = [join('ana'), join('bia')];
  ana.links.sync(new Set(['bia']));
  bia.links.sync(new Set(['ana']));
  await wait(20_000);
  expect(ana.links.send('bia', packet)).toBe(false);
});
