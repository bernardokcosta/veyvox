// What a game imports to talk to Veyvox (crates/server/src/http/game_pages/veyvox.js). The app around
// it is played by this test.
import assert from 'node:assert/strict';
import { afterEach, beforeEach, describe, mock, test } from 'node:test';

const MODULE = '../crates/server/src/http/game_pages/veyvox.js';
const START = {
  type: 'host:init', gameId: 'arena', version: '1.0.0', roomId: 'r1', channelId: '5', spaceId: '4',
  user: { id: '7', username: 'alice', displayName: 'Alice', avatarUrl: null },
  locale: 'pt', reducedMotion: false, audio: { deafened: false, sfxVolume: 0.5 },
  focusReason: null, visibilityReason: 'shown', stored: { best: '12' },
};

let imports = 0;
let now;
let said;
let listeners;
let parent;
let veyvox;

/** Lets time go by in small steps, as it does. */
function wait(ms) {
  for (let gone = 0; gone < ms; gone += 1) {
    now += 1;
    mock.timers.tick(1);
  }
}

const settle = () => new Promise((resolve) => { setImmediate(resolve); });
const tell = (data, ports = []) => listeners.message.forEach((listener) => listener({ source: parent, data, ports }));
const press = (event) => listeners[event.type].forEach((listener) => listener(event));
const load = () => import(`${MODULE}?${imports += 1}`);

beforeEach(async () => {
  now = 1_000;
  said = [];
  listeners = { message: [], keydown: [], keyup: [] };
  parent = { postMessage: (message) => said.push(message) };
  globalThis.window = { parent, addEventListener: (type, listener) => listeners[type].push(listener) };
  mock.method(performance, 'now', () => now);
  mock.timers.enable({ apis: ['setTimeout'] });
  const { open } = await load();
  const opened = open();
  tell(START);
  veyvox = await opened;
  said = [];
});

afterEach(() => {
  mock.timers.reset();
  mock.restoreAll();
  delete globalThis.window;
});

test('says which messages it knows, and has everything once it is answered', async () => {
  const { open } = await load();
  const opened = open();

  assert.deepEqual(said, [{ type: 'game:ready', protocol: 1 }]);
  tell(START);
  const there = await opened;
  assert.equal(await open(), there);
  assert.deepEqual(there.game, { id: 'arena', version: '1.0.0' });
  assert.deepEqual(there.room, { id: 'r1', channelId: '5', spaceId: '4' });
  assert.equal(there.user.displayName, 'Alice');
  assert.deepEqual(there.audio, { isDeafened: false, volume: 0.5 });
  assert.equal(there.isFocused, true);
  assert.equal(there.isVisible, true);
});

test('a page that stands alone has no Veyvox', async () => {
  globalThis.window.parent = globalThis.window;
  const { open } = await load();

  assert.equal(await open(), null);
});

test('only the page around it is believed', () => {
  listeners.message.forEach((listener) => listener({ source: {}, data: { type: 'host:locale_changed', locale: 'de' }, ports: [] }));

  assert.equal(veyvox.locale, 'pt');
});

test('a game learns why it lost the keyboard and whether it is seen', () => {
  const heard = [];
  veyvox.on('focus', (isFocused) => heard.push(['focus', isFocused, veyvox.focusLostTo]));
  veyvox.on('visibility', (isVisible) => heard.push(['visibility', isVisible, veyvox.visibility]));

  tell({ type: 'host:focus_changed', reason: 'chat' });
  tell({ type: 'host:visibility_changed', reason: 'minimized' });
  tell({ type: 'host:focus_changed', reason: null });

  assert.deepEqual(heard, [['focus', false, 'chat'], ['visibility', false, 'minimized'], ['focus', true, null]]);
});

test('keys are passed on, and a held one only once', () => {
  press({ type: 'keydown', code: 'KeyV', repeat: false });
  press({ type: 'keydown', code: 'KeyV', repeat: true });
  press({ type: 'keyup', code: 'KeyV', repeat: false });

  assert.deepEqual(said, [
    { type: 'game:key_event', code: 'KeyV', down: true },
    { type: 'game:key_event', code: 'KeyV', down: false },
  ]);
});

test('what was kept is there at once, and what is kept is passed on', () => {
  const { storage } = veyvox;
  assert.equal(storage.get('best'), '12');
  assert.equal(storage.get('worst'), null);

  storage.set('best', '13');
  storage.remove('best');
  storage.remove('best');

  assert.equal(storage.get('best'), null);
  assert.deepEqual(said, [
    { type: 'game:storage_set', key: 'best', value: '13' },
    { type: 'game:storage_set', key: 'best', value: null },
  ]);
  assert.throws(() => storage.set('', 'x'), RangeError);
  assert.throws(() => storage.set('big', 'é'.repeat(16_385)), RangeError);
});

test('what does not fit any more is refused and not lost in silence', () => {
  const { storage } = veyvox;
  const value = 'x'.repeat(32 * 1_024);
  const keys = Array.from({ length: 31 }, (_, at) => `map-${at}`);
  for (const key of keys) {
    storage.set(key, value);
  }

  assert.throws(() => storage.set('one-more', value), RangeError);
  assert.equal(storage.get('one-more'), null);

  // What it replaces does not count, and what was removed makes room.
  storage.set('map-0', value);
  storage.remove('map-1');
  storage.set('one-more', value);
  keys.forEach((key) => storage.remove(key));
  storage.remove('one-more');
});

test('the server of a game answers each question by itself', async () => {
  const state = veyvox.state({ page: 2 });
  const command = veyvox.command({ act: 'play' });
  const [first, second] = said;
  assert.deepEqual(first, { type: 'game:api_request', requestId: first.requestId, endpoint: 'state', method: 'GET', query: { page: '2' }, body: undefined });
  assert.deepEqual([second.endpoint, second.method, second.body], ['command', 'POST', { act: 'play' }]);

  tell({ type: 'host:api_response', requestId: second.requestId, ok: false, status: 400, code: 'game_full', error: 'Full' });
  tell({ type: 'host:api_response', requestId: first.requestId, ok: true, data: { round: 1 } });

  assert.deepEqual(await state, { round: 1 });
  await assert.rejects(command, { name: 'VeyvoxError', code: 'game_full', status: 400 });
});

test('a sound of its own is ready or says why not', async () => {
  const made = veyvox.sounds.make('shot', new Uint8Array([1, 2]));
  const broken = veyvox.sounds.make('step', new ArrayBuffer(1));
  assert.deepEqual(new Uint8Array(said[0].wav), new Uint8Array([1, 2]));

  tell({ type: 'host:audio_sfx_registered', id: 'shot', ok: true });
  tell({ type: 'host:audio_sfx_registered', id: 'step', ok: false, code: 'not_wav' });

  await made;
  await assert.rejects(broken, { code: 'not_wav' });
});

describe('the line to the room', () => {
  /** How far away the room is, each way, and what its clock has more than this one. */
  let way;
  let ahead;
  let isLost;
  let port;
  let sent;

  /** The app and the room: they answer questions after the time it takes. */
  function makePort() {
    sent = [];
    port = {
      onmessage: null,
      postMessage(message, transfer = []) {
        sent.push({ message, transfer });
        if (message.type === 'game:realtime_ping' && !isLost) {
          setTimeout(() => {
            const time = now + ahead;
            setTimeout(() => port.onmessage?.({ data: { type: 'host:realtime_pong', mark: message.mark, time } }), way);
          }, way);
        }
      },
    };
    return port;
  }

  const hear = (data) => port.onmessage?.({ data });
  const state = (change) => hear({ type: 'host:realtime_state', state: 'open', transport: 'quic', congested: false, ...change });
  const message = (data, change) => hear({ type: 'host:realtime_message', from: 'game', channel: 'fast', data, ...change });
  const pings = () => sent.filter(({ message: { type } }) => type === 'game:realtime_ping').length;

  async function connect() {
    const wanted = veyvox.connect();
    tell({ type: 'host:realtime_opened', maxFastBytes: 1_100, maxReliableBytes: 65_536 }, [makePort()]);
    hear({ type: 'host:realtime_peers', seat: 2, ticksPerSecond: 64, peers: [
      { userId: '7', displayName: 'Alice', avatarUrl: null, seat: 2, connected: true },
    ] });
    state({ state: 'connecting' });
    state({});
    wait(2 * way + 2);
    return await wanted;
  }

  beforeEach(() => {
    way = 20;
    ahead = 5_000;
    isLost = false;
  });

  test('is there once the time of the room is known', async () => {
    let line = null;
    const wanted = veyvox.connect().then((opened) => { line = opened; });
    assert.deepEqual(said, [{ type: 'game:realtime_open' }]);
    tell({ type: 'host:realtime_opened', maxFastBytes: 1_100, maxReliableBytes: 65_536 }, [makePort()]);
    state({});
    await settle();
    assert.equal(line, null);

    wait(40);
    await wanted;

    assert.equal(line.isOpen, true);
    assert.ok(Math.abs(line.time - (now + ahead)) < 1, `${line.time}`);
    assert.ok(Math.abs(line.roundTrip - 40) < 1);
  });

  test('knows its seat, the others, and how many steps there are', async () => {
    const line = await connect();

    assert.equal(line.seat, 2);
    assert.equal(line.ticksPerSecond, 64);
    assert.deepEqual(line.peers, [{ id: '7', displayName: 'Alice', avatarUrl: null, seat: 2, isConnected: true }]);
  });

  test('asks often at first and then four times a second', async () => {
    await connect();
    wait(350);
    const first = pings();
    wait(1_000);

    assert.equal(first, 8);
    assert.equal(pings() - first, 4);
  });

  test('its time never goes back and is put right so slowly that nobody sees it', async () => {
    const line = await connect();
    wait(2_000);
    ahead -= 40;

    let before = line.time;
    for (let step = 0; step < 4_000; step += 1) {
      wait(1);
      const { time } = line;
      assert.ok(time >= before, `${time} after ${before}`);
      assert.ok(time - before >= 0.9 && time - before <= 1.1, `a step of ${time - before}`);
      before = time;
    }

    assert.ok(Math.abs(line.time - (now + ahead)) < 1, `${line.time - now - ahead}`);
  });

  test('an answer that took long does not disturb its time', async () => {
    const line = await connect();
    wait(1_000);
    way = 90;
    wait(300);
    way = 20;
    wait(600);

    assert.ok(Math.abs(line.time - (now + ahead)) < 1, `${line.time - now - ahead}`);
  });

  test('says how much is lost', async () => {
    const line = await connect();
    wait(3_000);
    assert.equal(line.loss, 0);

    isLost = true;
    wait(6_000);

    assert.ok(line.loss > 0.4 && line.loss < 0.7, `${line.loss}`);
  });

  test('keeps messages until somebody listens, in their order', async () => {
    const line = await connect();
    message('a');
    message(new Uint8Array([1]).buffer, { channel: 'reliable', from: '9' });
    const heard = [];

    line.on('message', ({ data, from, reliable }) => heard.push([data, from, reliable]));
    message('b');

    assert.deepEqual(heard.map(([data]) => (typeof data === 'string' ? data : data.byteLength)), ['a', 1, 'b']);
    assert.deepEqual(heard[1].slice(1), ['9', true]);
  });

  test('sends a copy, so that a game can use its buffer again', async () => {
    const line = await connect();
    sent = [];
    const buffer = new Uint8Array([0, 1, 2, 3]);

    assert.equal(line.send(buffer.subarray(1, 3)), true);
    assert.equal(line.send('all', { to: 'all', reliable: true }), true);
    assert.equal(line.send('one', { to: '9' }), true);

    assert.equal(buffer.byteLength, 4);
    assert.deepEqual(new Uint8Array(sent[0].message.data), new Uint8Array([1, 2]));
    assert.deepEqual(sent[0].transfer, [sent[0].message.data]);
    assert.deepEqual(sent.map(({ message: { to, channel } }) => [to, channel]), [['game', 'fast'], ['all', 'reliable'], [['9'], 'fast']]);
    assert.throws(() => line.send(new Uint8Array(1_101)), RangeError);
    assert.throws(() => line.send(7), TypeError);
  });

  test('goes on by itself after it was away, without sending meanwhile', async () => {
    const line = await connect();
    const heard = [];
    line.on('away', () => heard.push('away'));
    line.on('open', () => heard.push('open'));

    state({ state: 'reconnecting' });
    assert.equal(line.send('x'), false);
    state({});
    wait(60);

    assert.deepEqual(heard, ['away', 'open']);
    assert.equal(line.send('x'), true);
  });

  test('says why it is over, and is quiet then', async () => {
    const line = await connect();
    const heard = [];
    line.on('error', ({ code }) => heard.push(['error', code]));
    line.on('close', ({ code }) => heard.push(['close', code]));

    hear({ type: 'host:realtime_error', code: 'too_fast' });
    hear({ type: 'host:realtime_error', code: 'replaced' });
    state({ state: 'closed' });
    const asked = pings();
    wait(1_000);

    assert.deepEqual(heard, [['error', 'too_fast'], ['error', 'replaced'], ['close', 'replaced']]);
    assert.equal(pings(), asked);
    assert.equal(line.isOpen, false);
  });

  test('a room that cannot be reached is an error', async () => {
    const refused = veyvox.connect();
    tell({ type: 'host:realtime_refused', code: 'game_channel_unavailable' });
    await assert.rejects(refused, { code: 'game_channel_unavailable' });

    const closed = veyvox.connect();
    tell({ type: 'host:realtime_opened', maxFastBytes: 1_100, maxReliableBytes: 65_536 }, [makePort()]);
    hear({ type: 'host:realtime_error', code: 'unreachable' });
    state({ state: 'closed' });
    await assert.rejects(closed, { code: 'unreachable' });
  });
});
