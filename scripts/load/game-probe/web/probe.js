// Plays the network and drawing pattern of a real-time action game and measures
// it. The account named `load_0` is the host of the match: it sends every guest
// a 1200-byte snapshot 20 times a second and a ping 30 times a second to one of
// them. Guests send 60 small commands a second. All on `fast`.
'use strict';

const SNAPSHOT = 1, COMMAND = 2, PING = 3, PONG = 4;
const SNAPSHOT_MS = 50, COMMAND_MS = 1000 / 60, PING_MS = 1000 / 30, LOST_AFTER_MS = 2000;
/** Main-thread work per drawn frame, like a game on a slow computer. */
window.probeFrameWork = 8;

const post = (message, transfer) => parent.postMessage(message, location.ancestorOrigins[0], transfer ?? []);
const now = () => performance.timeOrigin + performance.now();
const log = document.getElementById('log');

let isHost = false;
let peers = [];
let open = false;
let congested = false;

function fresh() {
  return {
    startedAt: now(), rtt: [], hostToGame: [], arrivalGaps: [], frameGaps: [], pings: new Map(), sent: 0, lost: 0,
    lastArrival: 0, received: 0, congestedMs: 0, congestedAt: congested ? now() : 0, congestions: 0,
    focus: [], keysLost: 0, pointerLockLost: 0, states: [],
  };
}
let run = fresh();

function summary(values) {
  const sorted = [...values].sort((a, b) => a - b);
  const at = (share) => Math.round((sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))] ?? 0) * 100) / 100;
  return { count: sorted.length, median: at(0.5), p95: at(0.95), p99: at(0.99), max: at(1) };
}

function send(to, bytes) {
  // `sentAt` is read only by Veyvox's own measuring; a normal game has no such field.
  if (to.length > 0) post({ type: 'game:realtime_send', to, channel: 'fast', data: bytes.buffer, sentAt: now() }, [bytes.buffer]);
}

function packet(size, kind, id = 0) {
  const bytes = new Uint8Array(size);
  bytes[0] = kind;
  new DataView(bytes.buffer).setUint32(1, id);
  return bytes;
}

function every(ms, work) {
  // A worker's clock, as a real game uses: page timers slow down when hidden.
  const code = `setInterval(() => postMessage(0), ${ms})`;
  const worker = new Worker(URL.createObjectURL(new Blob([code], { type: 'text/javascript' })));
  worker.onmessage = work;
}

const reachable = () => peers.filter((peer) => peer.connected).map((peer) => peer.userId);

let pingId = 0;
function start() {
  if (isHost) {
    every(SNAPSHOT_MS, () => { if (open && !congested) for (const id of reachable()) send([id], packet(1199, SNAPSHOT)); });
    every(PING_MS, () => {
      const target = reachable().sort()[0];
      if (!open || !target) return;
      pingId += 1;
      run.pings.set(pingId, now());
      run.sent += 1;
      send([target], packet(40, PING, pingId));
      for (const [id, at] of run.pings) {
        if (now() - at < LOST_AFTER_MS) break;
        run.pings.delete(id);
        run.lost += 1;
      }
    });
    every(1000, () => post({ type: 'game:perf_report', report: report() }));
  } else {
    every(COMMAND_MS, () => {
      const host = peers.find((peer) => peer.displayName === 'load_0' && peer.connected);
      if (open && host) send([host.userId], packet(40, COMMAND));
    });
  }
}

function report() {
  const { startedAt, rtt, hostToGame, arrivalGaps, frameGaps, sent, lost, received, congestedMs, congestions, focus, states, keysLost, pointerLockLost } = run;
  return {
    seconds: (now() - startedAt) / 1000, rtt: summary(rtt), hostToGame: summary(hostToGame), arrivalGaps: summary(arrivalGaps),
    frameGaps: summary(frameGaps), pingsSent: sent, pingsLost: lost, received, peers: peers.length, directPeers: peers.filter((peer) => peer.direct).length,
    congestions, congestedMs: Math.round(congestedMs), focus, states: states.slice(-5), keysLost, pointerLockLost,
  };
}
window.probeReport = report;
window.probeReset = () => { run = fresh(); };

function onData(message) {
  const at = now();
  run.received += 1;
  if (typeof message.receivedAt === 'number') run.hostToGame.push(at - message.receivedAt);
  const view = new DataView(message.data);
  const kind = view.getUint8(0);
  if (kind === PING) return send([message.from], packet(40, PONG, view.getUint32(1)));
  if (kind !== PONG && isHost) return;
  if (run.lastArrival) run.arrivalGaps.push(at - run.lastArrival);
  run.lastArrival = at;
  if (kind !== PONG) return;
  const id = view.getUint32(1);
  const sentAt = run.pings.get(id);
  if (sentAt === undefined) return;
  run.pings.delete(id);
  run.rtt.push(at - sentAt);
}

window.addEventListener('message', ({ data: message }) => {
  switch (message?.type) {
    case 'host:init':
      isHost = message.user.displayName === 'load_0';
      post({ type: 'game:set_keys', codes: ['KeyW', 'KeyA', 'KeyS', 'KeyD', 'Space'] });
      post({ type: 'game:set_presentation', immersive: true, orientation: 'any', keepAwake: false });
      post({ type: 'game:realtime_open', requestId: 'probe' });
      start();
      if (isHost) draw();
      break;
    case 'host:realtime_state':
      open = message.state === 'open';
      run.states.push({ ...message, at: Math.round(now() - run.startedAt) });
      if (message.congested && !congested) {
        run.congestions += 1;
        run.congestedAt = now();
      } else if (!message.congested && congested) run.congestedMs += now() - run.congestedAt;
      congested = message.congested;
      break;
    case 'host:realtime_peers': peers = message.peers; break;
    case 'host:realtime_message': onData(message); break;
    case 'host:focus_changed': run.focus.push({ focused: message.focused, reason: message.reason, at: Math.round(now() - run.startedAt) }); break;
  }
});

const held = new Set();
for (const [type, down] of [['keydown', true], ['keyup', false]]) {
  window.addEventListener(type, (event) => {
    if (down) held.add(event.code); else held.delete(event.code);
    if (!event.repeat) post({ type: 'game:key_event', code: event.code, down });
  });
}
window.addEventListener('blur', () => { run.keysLost += 1; });
const canvas = document.getElementById('view');
canvas.addEventListener('mousedown', () => { if (!document.pointerLockElement) void canvas.requestPointerLock(); });
document.addEventListener('pointerlockchange', () => { if (!document.pointerLockElement) run.pointerLockLost += 1; });
window.probeHeld = () => ({ keys: [...held], locked: document.pointerLockElement === canvas, focused: document.hasFocus() });

function draw() {
  const gl = canvas.getContext('webgl');
  let last = 0;
  const frame = (at) => {
    requestAnimationFrame(frame);
    if (last) run.frameGaps.push(at - last);
    last = at;
    canvas.width = innerWidth;
    canvas.height = innerHeight;
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.clearColor(0.05, 0.08 + 0.05 * Math.sin(at / 500), 0.1, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const end = performance.now() + window.probeFrameWork;
    while (performance.now() < end);
    if (run.frameGaps.length % 30 === 0) log.textContent = `rtt ${run.rtt.at(-1)?.toFixed(1) ?? '-'} ms, ${peers.length} peers`;
  };
  requestAnimationFrame(frame);
}

post({ type: 'game:ready' });
