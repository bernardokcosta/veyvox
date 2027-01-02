/**
 * How a game talks to Veyvox. The server puts this file into the folder of every game:
 *
 *     import { open } from './veyvox.js';
 *     const veyvox = await open();
 *
 * What there is stands in `veyvox.d.ts` and in `docs/systems/games-platform.md`. The messages in
 * here are between this file and the app, and change without notice.
 */

/** The version of these messages, `PAGE_PROTOCOL` of the app. */
const PROTOCOL = 1;

/** How often the room is asked for its time, and how often while that is not known well. */
const PING_MS = 250;
const FIRST_PING_MS = 50;
const FIRST_PINGS = 8;
/** A question without an answer for this long is lost. */
const LOST_AFTER_MS = 1_000;
/** The questions that count for what gets lost: about ten seconds. */
const LOSS_WINDOW = 40;
/** The answers the time is taken from, two seconds: the one that was fastest knows best. */
const TIME_WINDOW = 8;
/** How fast the time is put right, as a part of the time that goes by. Nobody sees that much. */
const SLEW = 0.05;
/** A time that is wrong by more than this is of another match, or of a room that stood still. */
const JUMP_MS = 250;
/** What may wait for a game that does not listen yet. */
const MAX_HELD = 1_024;

const MAX_KEY_LENGTH = 128;
const MAX_VALUE_BYTES = 32 * 1_024;
/** All keys and values together. */
const MAX_STORED_BYTES = 1_024 * 1_024;

const encoder = new TextEncoder();
const sizeOf = (text) => encoder.encode(text).byteLength;

/** Something that Veyvox, or the server of a game, did not do. `code` says why. */
export class VeyvoxError extends Error {
  constructor(code, message = code, status = 0) {
    super(message);
    this.name = 'VeyvoxError';
    this.code = code;
    this.status = status;
  }
}

/** Calls whoever listens. One that fails does not keep the others from hearing it. */
class Listeners {
  #all = new Map();

  on(type, listener) {
    let listeners = this.#all.get(type);
    if (!listeners) {
      listeners = new Set();
      this.#all.set(type, listeners);
    }
    listeners.add(listener);
    return () => listeners.delete(listener);
  }

  has(type) {
    return (this.#all.get(type)?.size ?? 0) > 0;
  }

  tell(type, value) {
    for (const listener of this.#all.get(type) ?? []) {
      try {
        listener(value);
      } catch (error) {
        reportError(error);
      }
    }
  }
}

/** The time of the room, from questions that were answered. It is steady and never goes back. */
class Clock {
  #samples = [];
  /** What is added to the time of this computer, and what should be. */
  #offset = null;
  #target = 0;
  #readAt = 0;
  #last = 0;

  /** The room had `time` somewhere between `sentAt` and now. */
  learn(sentAt, time, now) {
    const roundTrip = now - sentAt;
    this.#samples.push({ roundTrip, offset: time + roundTrip / 2 - now });
    if (this.#samples.length > TIME_WINDOW) {
      this.#samples.shift();
    }
    const best = this.#samples.reduce((a, b) => (b.roundTrip <= a.roundTrip ? b : a));
    this.#target = best.offset;
    if (this.#offset === null || Math.abs(this.#target - this.#offset) > JUMP_MS) {
      this.#offset = this.#target;
      this.#readAt = now;
      this.#last = now + this.#offset;
    }
  }

  /** Another connection: nothing that was known has to be true. */
  forget() {
    this.#samples = [];
  }

  read(now) {
    if (this.#offset === null) {
      return 0;
    }
    const most = Math.max(0, now - this.#readAt) * SLEW;
    const wrong = this.#target - this.#offset;
    this.#offset += Math.min(most, Math.max(-most, wrong));
    this.#readAt = now;
    this.#last = Math.max(this.#last, now + this.#offset);
    return this.#last;
  }
}

/** How good the connection is, from the same questions. */
class Meter {
  #sent = [];
  roundTrip = 0;
  jitter = 0;

  asked(now) {
    this.#sent.push({ at: now, isAnswered: false });
    if (this.#sent.length > LOSS_WINDOW) {
      this.#sent.shift();
    }
  }

  /** Whether that question was one of this connection, and not answered before. */
  answered(sentAt, now) {
    const question = this.#sent.find(({ at, isAnswered }) => at === sentAt && !isAnswered);
    if (!question) {
      return false;
    }
    question.isAnswered = true;
    const measured = now - sentAt;
    if (this.roundTrip === 0) {
      this.roundTrip = measured;
      this.jitter = measured / 2;
    } else {
      this.jitter += (Math.abs(measured - this.roundTrip) - this.jitter) / 4;
      this.roundTrip += (measured - this.roundTrip) / 8;
    }
    return true;
  }

  loss(now) {
    const settled = this.#sent.filter(({ at, isAnswered }) => isAnswered || now - at > LOST_AFTER_MS);
    const lost = settled.filter(({ isAnswered }) => !isAnswered);
    return settled.length > 0 ? lost.length / settled.length : 0;
  }

  forget() {
    this.#sent = [];
    this.roundTrip = 0;
    this.jitter = 0;
  }
}

/** The bytes of an `ArrayBuffer` or of a view into one, on their own. */
function copyOf(data) {
  if (data instanceof ArrayBuffer) {
    return data.slice(0);
  }
  if (ArrayBuffer.isView(data)) {
    return data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength);
  }
  throw new TypeError('Only text, an ArrayBuffer or a view into one can be sent.');
}

/** The connection of a game to its rules on the server, and to the other players. */
class Line {
  #port;
  #listeners = new Listeners();
  #clock = new Clock();
  #meter = new Meter();
  #maxFast;
  #maxReliable;
  #timer = null;
  #pings = 0;
  /** What came before the game could hear it. */
  #held = [];
  /** Whether everything is known that a game relies on, and not only that it is connected. */
  #isOpen = false;
  #isConnected = false;
  #isOver = false;
  #isCongested = false;
  #trouble = null;
  #seat = 0;
  #peers = Object.freeze([]);
  #ticksPerSecond = null;
  #isReady;

  constructor(port, { maxFastBytes, maxReliableBytes }, isReady) {
    this.#port = port;
    this.#maxFast = maxFastBytes;
    this.#maxReliable = maxReliableBytes;
    this.#isReady = isReady;
    port.onmessage = ({ data }) => this.#hear(data);
  }

  get isOpen() { return this.#isOpen; }

  get isCongested() { return this.#isCongested; }

  get seat() { return this.#seat; }

  get peers() { return this.#peers; }

  get ticksPerSecond() { return this.#ticksPerSecond; }

  get time() { return this.#clock.read(performance.now()); }

  get roundTrip() { return this.#meter.roundTrip; }

  get jitter() { return this.#meter.jitter; }

  get loss() { return this.#meter.loss(performance.now()); }

  on(type, listener) {
    const stop = this.#listeners.on(type, listener);
    if (type === 'message') {
      this.#release();
    }
    return stop;
  }

  send(data, { to = 'game', reliable = false } = {}) {
    const isText = typeof data === 'string';
    const content = isText ? data : copyOf(data);
    const size = isText ? sizeOf(data) : content.byteLength;
    const most = reliable ? this.#maxReliable : this.#maxFast;
    if (size > most) {
      throw new RangeError(`A message of ${size} bytes is too large, ${most} is the most.`);
    }
    if (!this.#isOpen) {
      return false;
    }
    const isOne = typeof to === 'string' && to !== 'game' && to !== 'all';
    this.#port.postMessage({
      type: 'game:realtime_send',
      to: isOne ? [to] : to,
      channel: reliable ? 'reliable' : 'fast',
      data: content,
    }, isText ? [] : [content]);
    return true;
  }

  close() {
    if (!this.#isOver) {
      this.#port.postMessage({ type: 'game:realtime_close' });
      this.#end(null);
    }
  }

  #hear(message) {
    if (this.#isOver) {
      return;
    }
    switch (message.type) {
      case 'host:realtime_message':
        this.#deliver({ data: message.data, from: message.from, reliable: message.channel === 'reliable' });
        break;
      case 'host:realtime_pong':
        this.#learn(message);
        break;
      case 'host:realtime_peers':
        this.#seat = message.seat;
        this.#ticksPerSecond = message.ticksPerSecond ?? null;
        this.#peers = Object.freeze(message.peers.map(({ userId, displayName, avatarUrl, seat, connected }) => (
          Object.freeze({ id: userId, displayName, avatarUrl, seat, isConnected: connected })
        )));
        this.#listeners.tell('peers', this.#peers);
        break;
      case 'host:realtime_state':
        this.#follow(message);
        break;
      case 'host:realtime_error':
        // One of these ends it. What the state says right after has to know why.
        this.#trouble = message.code;
        if (this.#isOpen) {
          this.#listeners.tell('error', { code: message.code });
        }
        break;
    }
  }

  #follow({ state, congested }) {
    if (state === 'closed') {
      this.#end(this.#trouble ?? 'closed');
      return;
    }
    if (congested !== this.#isCongested) {
      this.#isCongested = congested;
      this.#listeners.tell('congested', congested);
    }
    const isConnected = state === 'open';
    if (isConnected === this.#isConnected) {
      return;
    }
    this.#isConnected = isConnected;
    clearTimeout(this.#timer);
    if (isConnected) {
      this.#clock.forget();
      this.#meter.forget();
      this.#trouble = null;
      this.#pings = 0;
      this.#ask();
    } else if (this.#isOpen) {
      this.#isOpen = false;
      this.#listeners.tell('away');
    }
  }

  #ask() {
    const now = performance.now();
    this.#meter.asked(now);
    this.#port.postMessage({ type: 'game:realtime_ping', mark: now });
    this.#pings += 1;
    this.#timer = setTimeout(() => this.#ask(), this.#pings < FIRST_PINGS ? FIRST_PING_MS : PING_MS);
  }

  #learn({ mark, time }) {
    const now = performance.now();
    if (!this.#isConnected || !this.#meter.answered(mark, now)) {
      return;
    }
    this.#clock.learn(mark, time, now);
    if (!this.#isOpen) {
      this.#isOpen = true;
      this.#isReady(null);
      this.#listeners.tell('open');
      this.#release();
    }
  }

  #deliver(message) {
    if (this.#isOpen && this.#held.length === 0 && this.#listeners.has('message')) {
      this.#listeners.tell('message', message);
    } else if (this.#held.length < MAX_HELD) {
      this.#held.push(message);
    }
  }

  #release() {
    if (this.#isOpen && this.#listeners.has('message')) {
      const held = this.#held;
      this.#held = [];
      for (const message of held) {
        this.#listeners.tell('message', message);
      }
    }
  }

  #end(code) {
    this.#isOver = true;
    this.#isOpen = false;
    this.#isConnected = false;
    clearTimeout(this.#timer);
    this.#port.onmessage = null;
    this.#isReady(new VeyvoxError(code ?? 'closed'));
    this.#listeners.tell('close', { code });
  }
}

/** What a game keeps on this computer. Everything is there from the beginning. */
class Storage {
  #values;
  #size = 0;
  #say;

  constructor(stored, say) {
    this.#values = new Map(Object.entries(stored));
    for (const [key, value] of this.#values) {
      this.#size += sizeOf(key) + sizeOf(value);
    }
    this.#say = say;
  }

  get(key) {
    return this.#values.get(key) ?? null;
  }

  set(key, value) {
    if (value === null) {
      this.remove(key);
      return;
    }
    if (typeof key !== 'string' || key.length === 0 || key.length > MAX_KEY_LENGTH) {
      throw new RangeError(`A key has 1 to ${MAX_KEY_LENGTH} letters.`);
    }
    if (typeof value !== 'string' || sizeOf(value) > MAX_VALUE_BYTES) {
      throw new RangeError(`A value is text of up to ${MAX_VALUE_BYTES} bytes.`);
    }
    const size = this.#size - this.#sizeAt(key) + sizeOf(key) + sizeOf(value);
    if (size > MAX_STORED_BYTES) {
      throw new RangeError(`All values together have up to ${MAX_STORED_BYTES} bytes.`);
    }
    this.#size = size;
    this.#values.set(key, value);
    this.#say({ type: 'game:storage_set', key, value });
  }

  remove(key) {
    this.#size -= this.#sizeAt(key);
    if (this.#values.delete(key)) {
      this.#say({ type: 'game:storage_set', key, value: null });
    }
  }

  /** What a key takes up with its value, in bytes. */
  #sizeAt(key) {
    const value = this.#values.get(key);
    return value === undefined ? 0 : sizeOf(key) + sizeOf(value);
  }
}

/** Plays sounds where and as loud as whoever plays wants to hear them. */
class Sounds {
  #say;
  #waiting = new Map();

  constructor(say) {
    this.#say = say;
  }

  play(path, { volume = 1 } = {}) {
    this.#say({ type: 'game:audio_play_sfx', assetPath: path, volume });
  }

  playMade(id, { volume = 1 } = {}) {
    this.#say({ type: 'game:audio_play_sfx', sfxId: id, volume });
  }

  make(id, wav) {
    return new Promise((done, fail) => {
      this.#waiting.get(id)?.fail(new VeyvoxError('replaced'));
      this.#waiting.set(id, { done, fail });
      this.#say({ type: 'game:audio_register_sfx', id, wav: copyOf(wav) });
    });
  }

  playMusic(path, { volume = 1, loop = true } = {}) {
    this.#say({ type: 'game:audio_music_play', assetPath: path, volume, loop });
  }

  pauseMusic() {
    this.#say({ type: 'game:audio_music_pause' });
  }

  setMusicVolume(volume) {
    this.#say({ type: 'game:audio_music_volume', volume });
  }

  /** What became of a sound. Only for this file. */
  made({ id, ok, code }) {
    const waiting = this.#waiting.get(id);
    this.#waiting.delete(id);
    if (ok) {
      waiting?.done();
    } else {
      waiting?.fail(new VeyvoxError(code));
    }
  }
}

class Veyvox {
  #listeners = new Listeners();
  #questions = new Map();
  #lastQuestion = 0;
  #audio;
  #locale;
  #focusLostTo;
  #visibility;
  #presentation = Object.freeze({ immersive: false, orientation: 'any', keepAwake: false });
  #line = null;
  /** Whoever waits for a port. */
  #wanted = null;
  #sounds = new Sounds(say);

  constructor(start) {
    this.game = Object.freeze({ id: start.gameId, version: start.version });
    this.room = Object.freeze({ id: start.roomId, channelId: start.channelId, spaceId: start.spaceId });
    this.user = Object.freeze(start.user);
    this.reducedMotion = start.reducedMotion;
    this.storage = new Storage(start.stored, say);
    this.#locale = start.locale;
    this.#audio = audioOf(start.audio);
    this.#focusLostTo = start.focusReason ?? null;
    this.#visibility = start.visibilityReason;
  }

  get sounds() { return this.#sounds; }

  get audio() { return this.#audio; }

  get locale() { return this.#locale; }

  get isFocused() { return this.#focusLostTo === null; }

  get focusLostTo() { return this.#focusLostTo; }

  get isVisible() { return this.#visibility === 'shown'; }

  get visibility() { return this.#visibility; }

  get presentation() { return this.#presentation; }

  on(type, listener) {
    return this.#listeners.on(type, listener);
  }

  state(query) {
    return this.#ask('state', 'GET', query);
  }

  command(body, query) {
    return this.#ask('command', 'POST', query, body);
  }

  ranking(query) {
    return this.#ask('ranking', 'GET', query);
  }

  connect() {
    this.#line?.close();
    this.#line = null;
    this.#wanted?.fail(new VeyvoxError('replaced'));
    return new Promise((done, fail) => {
      this.#wanted = { done, fail };
      say({ type: 'game:realtime_open' });
    });
  }

  present({ immersive = false, orientation = 'any', keepAwake = false } = {}) {
    say({ type: 'game:set_presentation', immersive, orientation, keepAwake });
  }

  useKeys(codes) {
    say({ type: 'game:set_keys', codes: [...codes] });
  }

  minimize() {
    say({ type: 'game:minimize' });
  }

  leave() {
    say({ type: 'game:leave_room' });
  }

  #ask(endpoint, method, query = {}, body = undefined) {
    return new Promise((done, fail) => {
      const requestId = String(++this.#lastQuestion);
      this.#questions.set(requestId, { done, fail });
      const words = Object.entries(query).map(([name, value]) => [name, String(value)]);
      say({ type: 'game:api_request', requestId, endpoint, method, query: Object.fromEntries(words), body });
    });
  }

  /** Something that Veyvox says. Only for this file. */
  hear(message, [port]) {
    switch (message.type) {
      case 'host:api_response': {
        const question = this.#questions.get(message.requestId);
        this.#questions.delete(message.requestId);
        if (message.ok) {
          question?.done(message.data);
        } else {
          question?.fail(new VeyvoxError(message.code ?? 'internal_error', message.error, message.status));
        }
        break;
      }
      case 'host:changed':
        this.#listeners.tell('changed');
        break;
      case 'host:focus_changed':
        this.#focusLostTo = message.reason ?? null;
        this.#listeners.tell('focus', this.isFocused);
        break;
      case 'host:visibility_changed':
        this.#visibility = message.reason;
        this.#listeners.tell('visibility', this.isVisible);
        break;
      case 'host:audio_changed':
        this.#audio = audioOf(message);
        this.#listeners.tell('audio', this.#audio);
        break;
      case 'host:locale_changed':
        this.#locale = message.locale;
        this.#listeners.tell('locale', this.#locale);
        break;
      case 'host:presentation_changed': {
        const { immersive, orientation, keepAwake } = message;
        this.#presentation = Object.freeze({ immersive, orientation, keepAwake });
        this.#listeners.tell('presentation', this.#presentation);
        break;
      }
      case 'host:audio_sfx_registered':
        this.#sounds.made(message);
        break;
      case 'host:realtime_refused':
        this.#wanted?.fail(new VeyvoxError(message.code));
        this.#wanted = null;
        break;
      case 'host:realtime_opened': {
        const wanted = this.#wanted;
        this.#wanted = null;
        const line = new Line(port, message, (error) => (error ? wanted?.fail(error) : wanted?.done(line)));
        this.#line = line;
        break;
      }
    }
  }
}

const audioOf = ({ deafened, sfxVolume }) => Object.freeze({ isDeafened: deafened, volume: sfxVolume });

function say(message) {
  // The page around this one is of another origin, which is not known here.
  window.parent.postMessage(message, '*');
}

/** Whoever holds a key to speak in the call does so in a game too, which has the keyboard. */
function passKeysOn() {
  const pass = ({ code, type, repeat }) => {
    if (!repeat && code) {
      say({ type: 'game:key_event', code, down: type === 'keydown' });
    }
  };
  window.addEventListener('keydown', pass, { capture: true });
  window.addEventListener('keyup', pass, { capture: true });
}

let opened = null;

/** Opens the way to Veyvox. `null` in a page that is not within another one. */
export function open() {
  opened ??= window.parent === window ? Promise.resolve(null) : new Promise((done) => {
    let veyvox = null;
    window.addEventListener('message', ({ source, data, ports }) => {
      if (source !== window.parent || typeof data?.type !== 'string') {
        return;
      }
      if (veyvox) {
        veyvox.hear(data, ports);
      } else if (data.type === 'host:init') {
        veyvox = new Veyvox(data);
        passKeysOn();
        done(veyvox);
      }
    });
    say({ type: 'game:ready', protocol: PROTOCOL });
  });
  return opened;
}
