/**
 * Entry point of a game plugin's own process (see pluginProcess.ts), started
 * directly by `node`. It may read this one file and the plugin's directory and
 * nothing else, so it must stay self-contained: no runtime import except Node
 * builtins, and only TypeScript that Node can strip (no enums, no parameter
 * properties, no value imports from other files).
 *
 * Channels:
 * - stdin: requests of the server, read asynchronously so timers of the plugin run.
 * - fd 3: everything this process says, written synchronously.
 * - fd 4: answers to host calls, read synchronously, because the host API that
 *   plugins are written against returns values and not promises.
 */
import fs from 'node:fs';
import { registerHooks } from 'node:module';
import vm from 'node:vm';
import type { GameHostContext, VeyvoxGameServerPlugin } from './pluginTypes.js';
import type { PluginStatus } from './pluginRunner.js';

export const PLUGIN_CHILD_FLAG = '--veyvox-plugin-child';
export const MAX_FRAME_BYTES = 4 * 1024 * 1024;

const FD_OUT = 3;
const FD_REPLIES = 4;

/**
 * Last resort for a plugin stuck in a loop after the server was killed, when
 * nobody is left to kill it. Far above the server's own call timeout.
 */
const STUCK_CALL_MS = 15_000;

/** Builtins that only compute. Files, network, processes and threads are not here. */
const ALLOWED_BUILTINS = new Set([
  'assert',
  'assert/strict',
  'async_hooks',
  'buffer',
  'crypto',
  'events',
  'path',
  'path/posix',
  'path/win32',
  'perf_hooks',
  'punycode',
  'querystring',
  'stream',
  'stream/promises',
  'stream/web',
  'string_decoder',
  'timers',
  'timers/promises',
  'url',
  'util',
  'util/types',
  'zlib',
]);

export interface PluginInit {
  gameId: string;
  version: string;
  /** file: URL of the plugin's server entry. */
  entryUrl: string;
}

export interface PluginRequest {
  id: number;
  op: 'createRoom' | 'getState' | 'handleCommand' | 'listRooms' | 'status' | 'dispose';
  args: unknown[];
}

export interface WireError {
  name: string;
  message: string;
}

export type PluginMessage =
  | { type: 'ready' }
  | { type: 'failed'; message: string }
  | { type: 'result'; id: number; ok: true; value?: unknown; rss: number }
  | { type: 'result'; id: number; ok: false; error: WireError; rss: number }
  | { type: 'call'; method: string; args: unknown[] }
  | { type: 'cast'; method: string; args: unknown[] };

export type HostReply = { ok: true; value?: unknown } | { ok: false; error: WireError };

// ─── Framing: 4-byte little-endian length, then JSON ─────────────────────────

export function encodeFrame(message: unknown): Buffer {
  const body = Buffer.from(JSON.stringify(message), 'utf8');
  if (body.byteLength > MAX_FRAME_BYTES) throw new RangeError('Plugin message is too large');
  const frame = Buffer.allocUnsafe(4 + body.byteLength);
  frame.writeUInt32LE(body.byteLength, 0);
  body.copy(frame, 4);
  return frame;
}

export class FrameParser {
  private pending: Buffer = Buffer.alloc(0);

  /** Complete messages in `chunk`, in order. Throws on an oversized or malformed one. */
  *push(chunk: Buffer): Generator<unknown> {
    this.pending = this.pending.byteLength === 0 ? chunk : Buffer.concat([this.pending, chunk]);
    while (this.pending.byteLength >= 4) {
      const length = this.pending.readUInt32LE(0);
      if (length > MAX_FRAME_BYTES) throw new RangeError('Plugin message is too large');
      if (this.pending.byteLength < 4 + length) return;
      const body = this.pending.toString('utf8', 4, 4 + length);
      this.pending = this.pending.subarray(4 + length);
      yield JSON.parse(body) as unknown;
    }
  }
}

// ─── Synchronous pipe access ─────────────────────────────────────────────────

const sleeper = new Int32Array(new SharedArrayBuffer(4));

/**
 * A pipe may be non-blocking: libuv decides that per platform, and it is shared
 * by everything that uses the descriptor. "Try again" is therefore an ordinary
 * answer here, met with a short sleep instead of a busy loop.
 */
function whileNotReady(attempt: () => number): number {
  for (let tries = 0; ; tries += 1) {
    try {
      return attempt();
    } catch (err) {
      const { code } = err as NodeJS.ErrnoException;
      if (code === 'EINTR') continue;
      if (code !== 'EAGAIN' && code !== 'EWOULDBLOCK') throw err;
      Atomics.wait(sleeper, 0, 0, tries < 20 ? 0.05 : 1);
    }
  }
}

export interface SyncIo {
  readSync(fd: number, buffer: Buffer, offset: number, length: number, position: null): number;
  writeSync(fd: number, buffer: Buffer, offset: number, length: number): number;
}

export function writeAllSync(io: SyncIo, fd: number, data: Buffer): void {
  let offset = 0;
  while (offset < data.byteLength) {
    offset += whileNotReady(() => io.writeSync(fd, data, offset, data.byteLength - offset));
  }
}

function readExactlySync(io: SyncIo, fd: number, length: number): Buffer {
  const data = Buffer.allocUnsafe(length);
  let offset = 0;
  while (offset < length) {
    const count = whileNotReady(() => io.readSync(fd, data, offset, length - offset, null));
    if (count === 0) throw new Error('The server closed the channel');
    offset += count;
  }
  return data;
}

export function readFrameSync(io: SyncIo, fd: number): unknown {
  const length = readExactlySync(io, fd, 4).readUInt32LE(0);
  if (length > MAX_FRAME_BYTES) throw new RangeError('Plugin message is too large');
  return JSON.parse(readExactlySync(io, fd, length).toString('utf8')) as unknown;
}

// ─── Plugin handling shared with the inline mode ─────────────────────────────

export function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export function toWireError(err: unknown): WireError {
  return { name: err instanceof Error ? err.name : 'Error', message: errorMessage(err) };
}

/** Imports a plugin's server entry and creates its one instance. */
export async function loadPlugin(entryUrl: string, host: GameHostContext): Promise<VeyvoxGameServerPlugin> {
  const imported = (await import(entryUrl)) as Record<string, unknown>;
  const factory = imported.createGamePlugin;
  if (typeof factory !== 'function') {
    throw new Error(`Plugin "${host.gameId}" server module must export createGamePlugin(host)`);
  }
  const plugin: unknown = (factory as (host: GameHostContext) => unknown)(host);
  const methods = ['createRoom', 'getState', 'handleCommand', 'listRooms', 'tick', 'dispose'];
  if (
    typeof plugin !== 'object' ||
    plugin === null ||
    methods.some((method) => typeof (plugin as Record<string, unknown>)[method] !== 'function')
  ) {
    throw new Error(`Plugin "${host.gameId}" createGamePlugin(host) returned an invalid plugin interface`);
  }
  return plugin as VeyvoxGameServerPlugin;
}

export function readPluginStatus(
  plugin: VeyvoxGameServerPlugin,
  channelIds: string[],
  runTick: boolean,
): PluginStatus {
  const status: PluginStatus = { active: null, rooms: {} };
  if (runTick) {
    try {
      plugin.tick();
    } catch (err) {
      status.tickError = errorMessage(err);
    }
  }
  for (const channelId of channelIds) {
    try {
      status.rooms[channelId] = plugin.listRooms(channelId).map((room) => room.roomId);
    } catch {
      // Left out: the manager keeps the rooms it knows for this channel.
    }
  }
  if (typeof plugin.hasActiveRooms === 'function') {
    try {
      status.active = plugin.hasActiveRooms() === true;
    } catch {
      // Unknown: the manager falls back to the rooms it tracks itself.
    }
  }
  return status;
}

// ─── The process itself ──────────────────────────────────────────────────────

/**
 * Takes away what a game has no use for. Together with Node's permission model
 * this contains accidents and careless code. It is not a sandbox against a
 * plugin written to break out, and must not be described as one.
 */
function lockDown(): void {
  registerHooks({
    resolve(specifier, context, nextResolve) {
      const resolved = nextResolve(specifier, context);
      if (resolved.url.startsWith('node:') && !ALLOWED_BUILTINS.has(resolved.url.slice('node:'.length))) {
        throw new Error(`Game plugins may not import "${specifier}"`);
      }
      return resolved;
    },
  });
  const hide = (target: object, names: string[]): void => {
    for (const name of names) {
      if (name in target) {
        Object.defineProperty(target, name, { value: undefined, writable: false, configurable: false });
      }
    }
  };
  hide(process, [
    '_debugEnd',
    '_debugProcess',
    '_kill',
    '_linkedBinding',
    'binding',
    'dlopen',
    'execve',
    'getBuiltinModule',
    'kill',
    'loadEnvFile',
  ]);
  hide(globalThis, ['EventSource', 'WebSocket', 'WebSocketStream', 'fetch']);
}

/** Runs `work` under V8's watchdog, which can interrupt even an endless loop. */
function createGuard(): <T>(work: () => T) => T {
  const slot = '__veyvoxPluginCall';
  let current: () => unknown = () => undefined;
  Object.defineProperty(globalThis, slot, { value: () => current() });
  const script = new vm.Script(`${slot}()`);
  return <T>(work: () => T): T => {
    current = work;
    try {
      return script.runInThisContext({ timeout: STUCK_CALL_MS }) as T;
    } catch (err) {
      if ((err as NodeJS.ErrnoException | null)?.code === 'ERR_SCRIPT_EXECUTION_TIMEOUT') process.exit(1);
      throw err;
    }
  };
}

function createHost(init: PluginInit, send: (message: PluginMessage) => void): GameHostContext {
  const call = (method: string, args: unknown[]): unknown => {
    send({ type: 'call', method, args });
    let reply: HostReply;
    try {
      reply = readFrameSync(fs, FD_REPLIES) as HostReply;
    } catch {
      // Without the server there is nobody left to play with.
      process.exit(0);
    }
    if (reply.ok) return reply.value;
    const error = new Error(reply.error.message);
    error.name = reply.error.name;
    throw error;
  };
  const log = (level: 'info' | 'warn' | 'error') => (message: string, meta?: Record<string, unknown>) => {
    try {
      send({ type: 'cast', method: `log.${level}`, args: [String(message), meta] });
    } catch {
      // Meta that cannot be written as JSON must not break a game.
      send({ type: 'cast', method: `log.${level}`, args: [String(message).slice(0, 1000)] });
    }
  };
  return {
    gameId: init.gameId,
    version: init.version,
    getChannelSpaceId: (channelId) => call('getChannelSpaceId', [channelId]) as string | null,
    isUserInVoice: (channelId, userId) => call('isUserInVoice', [channelId, userId]) as boolean,
    notifyChannel: (channelId, roomId, roomListChanged) => {
      send({ type: 'cast', method: 'notifyChannel', args: [channelId, roomId, roomListChanged] });
    },
    getProfiles: (spaceId, userIds) =>
      call('getProfiles', [spaceId, userIds]) as ReturnType<GameHostContext['getProfiles']>,
    progression: {
      settleRound: (input) =>
        call('progression.settleRound', [input]) as ReturnType<GameHostContext['progression']['settleRound']>,
      readRanking: (spaceId, viewerUserId, page) =>
        call('progression.readRanking', [spaceId, viewerUserId, page]) as ReturnType<
          GameHostContext['progression']['readRanking']
        >,
    },
    log: { info: log('info'), warn: log('warn'), error: log('error') },
  };
}

function runChild(): void {
  const send = (message: PluginMessage): void => writeAllSync(fs, FD_OUT, encodeFrame(message));
  const fail = (err: unknown): never => {
    try {
      send({ type: 'failed', message: errorMessage(err).slice(0, 1000) });
    } finally {
      process.exit(1);
    }
  };
  // Covers timers and forgotten promises of the plugin too.
  process.on('uncaughtException', fail);
  process.on('unhandledRejection', fail);

  const guard = createGuard();
  let plugin: VeyvoxGameServerPlugin | null = null;

  const respond = (id: number, outcome: { ok: true; value: unknown } | { ok: false; error: unknown }): void => {
    const rss = process.memoryUsage.rss();
    try {
      if (outcome.ok) {
        send({ type: 'result', id, ok: true, value: outcome.value, rss });
        return;
      }
      send({ type: 'result', id, ok: false, error: toWireError(outcome.error), rss });
    } catch (err) {
      send({ type: 'result', id, ok: false, error: toWireError(err), rss });
    }
  };

  const run = (target: VeyvoxGameServerPlugin, { op, args }: PluginRequest): unknown => {
    switch (op) {
      case 'createRoom':
        return target.createRoom(...(args as Parameters<VeyvoxGameServerPlugin['createRoom']>));
      case 'getState':
        return target.getState(...(args as Parameters<VeyvoxGameServerPlugin['getState']>));
      case 'handleCommand':
        return target.handleCommand(...(args as Parameters<VeyvoxGameServerPlugin['handleCommand']>));
      case 'listRooms':
        return target.listRooms(...(args as Parameters<VeyvoxGameServerPlugin['listRooms']>));
      case 'status':
        return readPluginStatus(target, args[0] as string[], args[1] === true);
      case 'dispose':
        return target.dispose();
    }
  };

  const handle = (request: PluginRequest): void => {
    if (!plugin) return fail(new Error('Request before the plugin was ready'));
    const target = plugin;
    let value: unknown;
    try {
      value = guard(() => run(target, request));
    } catch (error) {
      respond(request.id, { ok: false, error });
      if (request.op === 'dispose') process.exit(0);
      return;
    }
    if (value instanceof Promise) {
      value.then(
        (settled: unknown) => respond(request.id, { ok: true, value: settled }),
        (error: unknown) => respond(request.id, { ok: false, error }),
      );
      return;
    }
    respond(request.id, { ok: true, value });
    if (request.op === 'dispose') process.exit(0);
  };

  const start = (init: PluginInit): void => {
    lockDown();
    loadPlugin(init.entryUrl, createHost(init, send)).then((loaded) => {
      plugin = loaded;
      send({ type: 'ready' });
    }, fail);
  };

  const parser = new FrameParser();
  let started = false;
  process.stdin.on('data', (chunk: Buffer) => {
    for (const message of parser.push(chunk)) {
      if (started) {
        handle(message as PluginRequest);
      } else {
        started = true;
        start(message as PluginInit);
      }
    }
  });
  // The server closed the pipe or died: never outlive it.
  process.stdin.on('close', () => process.exit(0));
  process.stdin.on('error', () => process.exit(0));
}

if (process.argv[2] === PLUGIN_CHILD_FLAG) runChild();
