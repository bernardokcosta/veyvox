/**
 * The page of the arena. What moves how is in `rules/`, which also runs here (`Client`): this hands
 * it the mouse, the keys and what comes from the server, and draws what it says.
 */
import { open } from './veyvox.js';
import { makeScene } from './scene.js';

const BUTTONS = { KeyW: 1, KeyS: 2, KeyA: 4, KeyD: 8, Space: 16 };
const FIRE = 32;
/** Radians for each step of the mouse. */
const TURNS = 0.0016;
const EYES = 1.6;
/** What `page_view` has, see `rules/src/exports.rs`. */
const OWN = 9;
const OTHER = 10;
const SEATS = 16;
/** The first byte of a reliable message. */
const HIT = 0;
const COLORS = [
  [0.95, 0.45, 0.35],
  [0.35, 0.75, 0.95],
  [0.95, 0.75, 0.3],
  [0.6, 0.85, 0.4],
  [0.8, 0.5, 0.95],
  [0.95, 0.55, 0.75],
  [0.45, 0.9, 0.8],
  [0.85, 0.85, 0.9],
];

const find = (name) => document.querySelector(name);
const veyvox = await open();
if (!veyvox) throw new Error('This page is for Veyvox.');

const nothing = () => {};
const loaded = await WebAssembly.instantiateStreaming(fetch('./rules.wasm'), {
  veyvox: { send: nothing, say: nothing },
});
const rules = loaded.instance.exports;
const scene = makeScene(find('canvas'));

// --- what the player does

const held = new Set();
let [yaw, pitch] = [0, 0];
let isFiring = false;
/** A click that is over before the next picture is a shot as well. */
let hasFired = false;

const hasMouse = () => document.pointerLockElement !== null;
find('#play').addEventListener('click', async () => {
  const canvas = find('canvas');
  await canvas.requestPointerLock({ unadjustedMovement: true }).catch(() => canvas.requestPointerLock());
});
document.addEventListener('pointerlockchange', () => {
  find('#play').hidden = hasMouse();
  isFiring = false;
});
addEventListener('mousemove', ({ movementX, movementY }) => {
  if (!hasMouse()) return;
  yaw -= movementX * TURNS;
  pitch = Math.max(-1.55, Math.min(1.55, pitch - movementY * TURNS));
});
addEventListener('mousedown', ({ button }) => {
  if (!hasMouse() || button !== 0) return;
  isFiring = true;
  hasFired = true;
});
addEventListener('mouseup', () => (isFiring = false));
addEventListener('keydown', ({ code }) => held.add(code));
addEventListener('keyup', ({ code }) => held.delete(code));
veyvox.on('focus', () => held.clear());
veyvox.useKeys(Object.keys(BUTTONS));

const buttons = () => {
  let all = isFiring || hasFired ? FIRE : 0;
  for (const code of held) all |= BUTTONS[code] ?? 0;
  return all;
};

// --- the server

await veyvox.command({ type: 'join' });
const line = await veyvox.connect();
rules.page_begin(line.seat);
const memory = (address, length) => new Uint8Array(rules.memory.buffer, address, length);

line.on('open', () => rules.page_begin(line.seat));
line.on('close', ({ code }) => {
  find('#play').textContent = `The connection is over (${code ?? 'closed'}).`;
  find('#play').hidden = false;
});
line.on('message', ({ data, reliable }) => {
  const message = new Uint8Array(data);
  if (!reliable) {
    memory(rules.allocate(message.length), message.length).set(message);
    rules.page_take();
  } else if (message[0] === HIT && message[1] === line.seat) {
    find('#aim').classList.add('hit');
    setTimeout(() => find('#aim').classList.remove('hit'), 90);
  }
});

// --- the picture

const blocks = new Float32Array(rules.memory.buffer, rules.page_blocks(), 6 * rules.page_block_count()).slice();
const names = () => new Map([[line.seat, veyvox.user.displayName], ...line.peers.map((it) => [it.seat, it.displayName])]);

function drawArena() {
  for (let at = 0; at < blocks.length; at += 6) {
    const color = at === 0 ? [0.36, 0.42, 0.4] : at < 30 ? [0.5, 0.55, 0.64] : [0.72, 0.62, 0.5];
    scene.add(blocks.subarray(at, at + 3), blocks.subarray(at + 3, at + 6), color);
  }
}

function drawPlayer([, x, y, z, turned, up, , , , isOut], color) {
  if (isOut) return;
  scene.add([x - 0.35, y, z - 0.35], [x + 0.35, y + 1.35, z + 0.35], color);
  scene.add([x - 0.2, y + 1.4, z - 0.2], [x + 0.2, y + 1.8, z + 0.2], [0.93, 0.8, 0.68]);
  // What they hold, where they look.
  const [forward, side] = [-Math.cos(turned) * Math.cos(up), -Math.sin(turned) * Math.cos(up)];
  const [gx, gy, gz] = [x + side * 0.55, y + 1.25 + Math.sin(up) * 0.5, z + forward * 0.55];
  scene.add([gx - 0.09, gy - 0.09, gz - 0.09], [gx + 0.09, gy + 0.09, gz + 0.09], [0.15, 0.16, 0.2]);
}

let [pictures, since] = [0, performance.now()];
function write(own, others) {
  pictures += 1;
  const now = performance.now();
  if (now - since < 500) return;
  const rate = Math.round((pictures * 1000) / (now - since));
  [pictures, since] = [0, now];
  const numbers = [
    `${rate} fps`,
    `${Math.round(line.roundTrip)} ms`,
    `${(line.loss * 100).toFixed(0)} % lost`,
    `${own[8].toFixed(1)} steps ahead`,
    `${own[7]} corrections`,
  ];
  find('#numbers').textContent = numbers.join('   ');
  find('#health').textContent = own[6] ? 'Back in a moment' : String(own[3]);
  const called = names();
  const scores = [[line.seat, own[5]], ...others.map(([seat, it]) => [seat, it[8]])];
  scores.sort(([, one], [, other]) => other - one);
  find('#scores').replaceChildren(
    ...scores.map(([seat, score]) => {
      const row = document.createElement('li');
      row.textContent = `${called.get(seat) ?? '?'}  ${score}`;
      return row;
    }),
  );
}

function frame() {
  requestAnimationFrame(frame);
  const length = rules.page_advance(line.time, line.roundTrip, line.jitter, buttons(), yaw, pitch);
  if (length > 0) {
    line.send(memory(rules.page_message(), length));
    hasFired = false;
  }
  const view = new Float32Array(rules.memory.buffer, rules.page_view(), OWN + OTHER * SEATS);
  const others = [];
  for (let seat = 0; seat < SEATS; seat += 1) {
    const at = OWN + seat * OTHER;
    if (view[at]) others.push([seat, view.subarray(at, at + OTHER)]);
  }

  scene.clear();
  drawArena();
  for (const [seat, other] of others) drawPlayer(other, COLORS[seat % COLORS.length]);
  scene.draw([view[0], view[1] + EYES, view[2]], yaw, pitch);
  write(view, others);
}

requestAnimationFrame(frame);
