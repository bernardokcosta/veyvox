// The direct connections of games in the app (crates/pages/src/page/links.js), which the engine
// for pages and the page for browsers run. Two of them play here against each other, without a network and without waiting.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import { beforeEach, test } from 'node:test';

const SOURCE = await fs.readFile(new URL('../crates/pages/src/page/links.js', import.meta.url), 'utf8');
/** The clock moves in steps of this. */
const STEP_MS = 50;
const PACKET = Uint8Array.of(0, 7);

/** Two connections that exchanged descriptions are joined, unless the network between them blocks it. */
let isBlocked;
let connections;
let clients;
let now;
let timers;

class FakeChannel {
  readyState = 'connecting';
  bufferedAmount = 0;
  peer = null;

  constructor(options) {
    this.options = options;
  }

  send(packet) {
    const data = packet.slice().buffer;
    if (!isBlocked) {
      queueMicrotask(() => this.peer?.onmessage?.({ data }));
    }
  }
}

class FakeConnection {
  connectionState = 'new';
  localDescription = null;
  candidates = [];

  constructor() {
    connections.push(this);
  }

  createDataChannel(_, options) {
    this.channel = new FakeChannel(options);
    return this.channel;
  }

  async setLocalDescription() {
    this.localDescription = { sdp: String(connections.indexOf(this)) };
    this.onicecandidate?.({ candidate: { toJSON: () => ({ candidate: 'mine', sdpMid: '0', sdpMLineIndex: 0 }) } });
  }

  async setRemoteDescription({ type, sdp }) {
    const other = connections[Number(sdp)];
    if (type !== 'answer' || isBlocked) {
      return;
    }
    this.channel.peer = other.channel;
    other.channel.peer = this.channel;
    for (const { channel } of [this, other]) {
      channel.readyState = 'open';
      channel.onopen?.();
    }
  }

  async addIceCandidate(candidate) {
    this.candidates.push(candidate);
  }

  close() {
    this.connectionState = 'closed';
    this.channel.readyState = 'closed';
  }
}

/** The script as the page has it, with this clock and these connections. */
function load(RTCPeerConnection = FakeConnection) {
  const globals = {
    RTCPeerConnection,
    performance: { now: () => now },
    setInterval: (run, every) => {
      const timer = { run, every, at: now + every };
      timers.add(timer);
      return timer;
    },
    clearInterval: (timer) => timers.delete(timer),
  };
  const make = new Function(...Object.keys(globals), `${SOURCE}\nreturn { Links, readSignal };`);
  return make(...Object.values(globals));
}

function join(id, { Links, readSignal } = load()) {
  const client = { packets: [], changes: 0, said: [] };
  client.links = new Links({
    selfId: id,
    iceServers: () => [{ urls: 'stun:example' }],
    signal: (to, signal) => {
      client.said.push(signal);
      queueMicrotask(() => clients.get(to)?.links.receive(id, readSignal(JSON.parse(JSON.stringify(signal)))));
    },
    onPacket: (_, packet) => client.packets.push([...packet]),
    onChange: () => {
      client.changes += 1;
    },
  });
  clients.set(id, client);
  return client;
}

async function wait(ms = 0) {
  const settle = () => new Promise((resolve) => setImmediate(resolve));
  await settle();
  for (const end = now + ms; now < end;) {
    now += STEP_MS;
    for (const timer of timers) {
      if (timer.at <= now) {
        timer.at += timer.every;
        timer.run();
      }
    }
    await settle();
  }
}

/** Two who play with each other. */
function pair(code) {
  const [ana, bia] = [join('ana', code), join('bia', code)];
  ana.links.sync(new Set(['bia']));
  bia.links.sync(new Set(['ana']));
  return [ana, bia];
}

beforeEach(() => {
  isBlocked = false;
  connections = [];
  clients = new Map();
  now = 1_000;
  timers = new Set();
});

test('two people are connected once, whoever comes first, and never wait for a lost packet', async () => {
  const bia = join('bia');
  bia.links.sync(new Set(['ana']));
  await wait(700);
  const ana = join('ana');
  ana.links.sync(new Set(['bia']));
  await wait(300);

  assert.equal(connections.length, 2);
  const { negotiated, ordered, maxRetransmits } = connections[0].channel.options;
  assert.deepEqual([negotiated, ordered, maxRetransmits], [true, false, 0]);
  assert.ok(connections.every(({ candidates }) => candidates.length === 1));
  assert.ok(ana.links.isOpen('bia') && bia.links.isOpen('ana'));
  assert.equal(bia.links.send('ana', PACKET), true);
  await wait();
  assert.deepEqual(ana.packets, [[0, 7]]);
  await wait(30_000);
  assert.deepEqual([ana.changes, bia.changes, connections.length], [1, 1, 2]);
});

test('a client that never says it knows how gets no address', async () => {
  const ana = join('ana');
  ana.links.sync(new Set(['old']));
  await wait(120_000);

  assert.equal(connections.length, 0);
  assert.equal(ana.links.send('old', PACKET), false);
  assert.ok(ana.said.every(({ type }) => type === 'ready'));
  // Asked again now and then, in case it was lost.
  assert.ok(ana.said.length < 7);
});

test('where no direct way opens the server is used, and it is tried again with growing waits', async () => {
  isBlocked = true;
  const [ana] = pair();
  await wait(60_000);

  assert.equal(ana.links.send('bia', PACKET), false);
  assert.ok(connections.length > 4 && connections.length < 10);
  assert.ok(connections.slice(0, -2).every(({ connectionState }) => connectionState === 'closed'));
  isBlocked = false;
  await wait(75_000);
  assert.ok(ana.links.isOpen('bia'));
});

test('a link that goes silent is left, and used again when it is heard', async () => {
  const [ana, bia] = pair();
  await wait(300);
  isBlocked = true;
  await wait(2_000);
  assert.deepEqual([ana.links.send('bia', PACKET), bia.links.send('ana', PACKET)], [false, false]);

  isBlocked = false;
  await wait(600);
  assert.deepEqual([ana.links.isOpen('bia'), bia.links.isOpen('ana'), connections.length], [true, true, 2]);
});

test('a packet that would wait behind others is dropped', async () => {
  const [ana, bia] = pair();
  await wait(300);
  connections[0].channel.bufferedAmount = 5_000;

  assert.equal(ana.links.send('bia', PACKET), true);
  await wait();
  assert.deepEqual(bia.packets, []);
});

test('somebody who opened the game again is connected again, and everything ends with it', async () => {
  const [ana, bia] = pair();
  await wait(2_000);
  bia.links.close();
  const again = join('bia');
  again.links.sync(new Set(['ana']));
  await wait(1_500);
  assert.ok(ana.links.isOpen('bia') && again.links.isOpen('ana'));

  ana.links.sync(new Set());
  assert.equal(ana.links.isOpen('bia'), false);
  again.links.close();
  assert.ok(connections.every(({ connectionState }) => connectionState === 'closed'));
});

test('somebody who keeps asking gets at most one connection a second', () => {
  const bia = join('bia');
  bia.links.sync(new Set(['ana']));
  for (let i = 0; i < 200; i += 1) {
    bia.links.receive('ana', { type: 'offer', attempt: `a${i}`, sdp: '0' });
  }
  assert.equal(connections.length, 1);

  const ana = join('ana');
  ana.links.sync(new Set(['zoe']));
  for (let i = 0; i < 200; i += 1) {
    ana.links.receive('zoe', { type: 'ready', session: `s${i}`, heard: null });
  }
  assert.equal(connections.length, 2);
});

test('what is not a signal is nothing', () => {
  const { readSignal } = load();
  for (const bad of [
    null, 'x', {}, { type: 'ready' }, { type: 'ready', session: 'x'.repeat(65) }, { type: 'offer', sdp: 'v=0' },
    { type: 'offer', attempt: 'a', sdp: 'x'.repeat(12_001) }, { type: 'candidate', attempt: 'a', candidate: 'x' },
    { type: 'candidate', attempt: 'a', candidate: { candidate: 'x'.repeat(1_001) } }, { type: 'bye', attempt: 'a' },
  ]) {
    assert.equal(readSignal(bad), null);
  }
});

test('without WebRTC the server carries the game', async () => {
  class Off {
    constructor() {
      throw new Error('off');
    }
  }
  const [ana] = pair(load(Off));
  await wait(20_000);

  assert.equal(ana.links.send('bia', PACKET), false);
});
