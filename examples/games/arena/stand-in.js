/**
 * What `try.mjs` has in the place of `veyvox.js`: the same calls, and the rules in this page instead of
 * on a server, behind a network that is as late as the address says (`?way=30&jitter=5&loss=1`). Two
 * others run about.
 */
const asked = new URLSearchParams(location.search);
const number = (name, usual) => Number(asked.get(name) ?? usual);
const network = { way: number('way', 20), jitter: number('jitter', 4), loss: number('loss', 0) / 100 };

const STEPS = 64;
const EVERYBODY = 255;
const OWN_SEAT = 0;
const OTHERS = [1, 2];
const INPUT = 7;

/** Calls this after the way of a message, or never. */
function send(call, isReliable) {
  if (!isReliable && Math.random() < network.loss) return;
  setTimeout(call, network.way + Math.random() * network.jitter);
}

/** What somebody without hands does: run in a circle. */
function wander(step) {
  const message = new DataView(new ArrayBuffer(4 + INPUT));
  message.setUint32(0, step, true);
  message.setUint8(4, 1);
  message.setUint16(5, (step * 220) % 65536, true);
  return new Uint8Array(message.buffer);
}

async function connect() {
  const hears = { message: [], open: [], away: [], close: [], peers: [] };
  let server;
  const tell = (seat, reliable, address, length) => {
    if (seat !== OWN_SEAT && seat !== EVERYBODY) return;
    const data = server.memory.buffer.slice(address, address + length);
    send(() => hears.message.forEach((hear) => hear({ data, from: 'game', reliable: reliable === 1 })), reliable === 1);
  };
  const module = await WebAssembly.instantiateStreaming(fetch('./rules.wasm'), { veyvox: { send: tell, say() {} } });
  server = module.instance.exports;
  const say = (seat, bytes) => {
    const at = server.allocate(bytes.length);
    new Uint8Array(server.memory.buffer, at, bytes.length).set(bytes);
    server.message(seat, 0, at, bytes.length);
  };

  for (const seat of [OWN_SEAT, ...OTHERS]) {
    server.enter(seat, 0, 0);
    server.latency(seat, 1000 * (2 * network.way + network.jitter));
  }
  const start = performance.now();
  let steps = 0;
  setInterval(() => {
    while (steps < ((performance.now() - start) * STEPS) / 1000) {
      for (const seat of OTHERS) say(seat, wander(steps + 1 + seat * 90));
      server.tick();
      steps += 1;
    }
  }, 4);

  const line = {
    seat: OWN_SEAT,
    peers: OTHERS.map((seat) => ({ id: String(seat), displayName: `Somebody ${seat}`, avatarUrl: null, seat, isConnected: true })),
    isOpen: true,
    isCongested: false,
    ticksPerSecond: STEPS,
    get time() {
      return performance.now() - start;
    },
    roundTrip: 2 * network.way + network.jitter,
    jitter: network.jitter / 2,
    loss: network.loss,
    on(type, hear) {
      hears[type]?.push(hear);
      return () => {};
    },
    send(data) {
      const bytes = data.slice();
      send(() => say(OWN_SEAT, bytes), false);
      return true;
    },
    close() {},
  };
  return line;
}

export async function open() {
  const nothing = () => () => {};
  return {
    user: { id: '1', username: 'alice', displayName: 'Alice', avatarUrl: null },
    on: nothing,
    useKeys() {},
    command: async () => ({}),
    connect,
  };
}
