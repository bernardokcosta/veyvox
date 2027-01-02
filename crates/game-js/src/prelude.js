// What a game finds around it, and how messages reach it. What the
// host has stands in crates/server/src/http/game_pages/server.d.ts. Called by engine.rs; `ask` sends a message to the
// server and returns its answer, `random` gives 32 random bits, `print` writes a line.
(function prelude(ask, random, print) {
  'use strict';

  const METHODS = ['createRoom', 'getState', 'handleCommand', 'listRooms', 'tick', 'dispose'];
  // A game can do without these. The server gets null then.
  const OPTIONAL = ['hasActiveRooms', 'handleSimulation'];
  // Taken now, so a game that changes them does not change the messages.
  const { parse, stringify } = JSON;

  const define = (name, value) =>
    Object.defineProperty(globalThis, name, { value, writable: true, enumerable: false, configurable: true });

  const hex = (value) => value.toString(16).padStart(8, '0');
  define('crypto', {
    getRandomValues(array) {
      const bytes = new Uint8Array(array.buffer, array.byteOffset, array.byteLength);
      for (let at = 0; at < bytes.length; at += 4) {
        const bits = random();
        for (let byte = 0; byte < 4 && at + byte < bytes.length; byte += 1) {
          bytes[at + byte] = bits >>> (8 * byte);
        }
      }
      return array;
    },
    randomUUID() {
      const version = ((random() & 0xffff0fff) | 0x4000) >>> 0;
      const variant = ((random() & 0x3fffffff) | 0x80000000) >>> 0;
      const digits = hex(random()) + hex(version) + hex(variant) + hex(random());
      return digits.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, '$1-$2-$3-$4-$5');
    },
  });

  const line = (values) =>
    print(values.map((value) => (typeof value === 'string' ? value : describe(value))).join(' '));
  function describe(value) {
    if (value instanceof Error) {
      return `${value.name}: ${value.message}`;
    }
    try {
      return stringify(value) ?? String(value);
    } catch {
      return String(value);
    }
  }
  const say = (...values) => line(values);
  define('console', { debug: say, error: say, info: say, log: say, trace: say, warn: say });

  const thrown = (error) => ({
    type: 'throw',
    name: error instanceof Error ? String(error.name) : 'Error',
    message: error instanceof Error ? String(error.message) : String(error),
  });

  function call(method, ...args) {
    const answer = parse(ask(stringify({ type: 'call', method, args })));
    if (answer.type === 'return') {
      return answer.value;
    }
    const error = new Error(answer.message);
    error.name = answer.name;
    throw error;
  }

  const log = (level) => (message, meta) => {
    try {
      call(`log.${level}`, String(message), meta);
    } catch {
      // Details that cannot be written as JSON must not break a game.
      call(`log.${level}`, String(message));
    }
  };

  const hostFor = ({ gameId, version }) => ({
    gameId,
    version,
    getChannelSpaceId: (channelId) => call('getChannelSpaceId', channelId),
    isUserInVoice: (channelId, userId) => call('isUserInVoice', channelId, userId),
    notifyChannel: (channelId, roomId, roomListChanged) => {
      call('notifyChannel', channelId, roomId, roomListChanged);
    },
    tellSimulation: (roomId, message) => {
      call('tellSimulation', roomId, message);
    },
    getProfiles: (spaceId, userIds) => call('getProfiles', spaceId, userIds),
    progression: {
      settleRound: (input) => call('progression.settleRound', input),
      readRanking: (spaceId, viewerUserId, page) => call('progression.readRanking', spaceId, viewerUserId, page),
    },
    log: { info: log('info'), warn: log('warn'), error: log('error') },
  });

  let plugin = null;

  function start(createGamePlugin, about) {
    if (typeof createGamePlugin !== 'function') {
      throw new Error('The server entry must export createGamePlugin(host)');
    }
    const created = createGamePlugin(hostFor(about));
    if (typeof created !== 'object' || created === null || METHODS.some((name) => typeof created[name] !== 'function')) {
      throw new Error('createGamePlugin(host) returned no game');
    }
    plugin = created;
    return null;
  }

  function run(createGamePlugin, { method, args }) {
    if (method === 'start') {
      return start(createGamePlugin, args[0]);
    }
    if (OPTIONAL.includes(method)) {
      return typeof plugin[method] === 'function' ? plugin[method](...args) : null;
    }
    if (!METHODS.includes(method)) {
      throw new Error(`There is no "${method}"`);
    }
    return plugin[method](...args);
  }

  const returned = (value) => stringify({ type: 'return', value });
  const failed = (error) => stringify(thrown(error));

  /** Answers one message, through `answer` because a game may return a promise. */
  return function dispatch(createGamePlugin, message, answer) {
    try {
      const value = run(createGamePlugin, parse(message));
      if (value instanceof Promise) {
        value.then(returned).catch(failed).then(answer);
      } else {
        answer(returned(value));
      }
    } catch (error) {
      answer(failed(error));
    }
  };
})
