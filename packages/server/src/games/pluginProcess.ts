import { spawn } from 'node:child_process';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import type { Readable, Writable } from 'node:stream';
import { fileURLToPath, pathToFileURL } from 'node:url';
import type { GameRoomSummary } from '@veyvox/shared/src/games.js';
import { GameProgressionError } from './gameProgression.js';
import {
  encodeFrame,
  errorMessage,
  FrameParser,
  PLUGIN_CHILD_FLAG,
  toWireError,
  type HostReply,
  type PluginInit,
  type PluginMessage,
  type PluginRequest,
  type WireError,
} from './pluginChild.js';
import type { PluginRunner, PluginStartSpec, PluginStatus } from './pluginRunner.js';
import { GamePluginError, type GameHostContext } from './pluginTypes.js';

export interface PluginProcessLimits {
  /** V8 heap of the process, in MiB. */
  memoryMb: number;
  callTimeoutMs?: number;
}

const CALL_TIMEOUT_MS = 5_000;
/** Also covers a slow first read of the files on a small host. */
const START_TIMEOUT_MS = 20_000;
/** How long `dispose()` may take before the process is killed. */
const DISPOSE_TIMEOUT_MS = 1_000;
/**
 * What an idle Node process already occupies, plus room for buffers. The heap
 * flag does not count buffers, so the resident size is checked as well.
 */
const MEMORY_OVERHEAD_MB = 160;
/** A timer this late means this process was the busy one, not the plugin. */
const LATE_TIMER_MS = 1_000;

/**
 * The child runs next to this file: TypeScript in development, tests and the
 * container (which starts the sources through tsx), JavaScript after `tsc`.
 * Node strips the types itself, so no loader is needed in the child.
 */
const CHILD_ENTRY = fileURLToPath(
  new URL(import.meta.url.endsWith('.ts') ? './pluginChild.ts' : './pluginChild.js', import.meta.url),
);

/** Nothing of the server's environment: it holds the JWT secret and the paths. */
function childEnvironment(): NodeJS.ProcessEnv {
  return {
    NODE_ENV: 'production',
    ...(process.env.TZ ? { TZ: process.env.TZ } : {}),
  };
}

/** Runs one host call for the plugin. The arguments come from the other process, so their types are checked. */
function runHostCall(host: GameHostContext, method: string, args: unknown[]): unknown {
  const text = (index: number): string => {
    const value = args[index];
    if (typeof value !== 'string') throw new TypeError(`${method}: argument ${index + 1} must be a string`);
    return value;
  };
  const object = (index: number): object => {
    const value = args[index];
    if (typeof value !== 'object' || value === null) {
      throw new TypeError(`${method}: argument ${index + 1} must be an object`);
    }
    return value;
  };
  switch (method) {
    case 'getChannelSpaceId':
      return host.getChannelSpaceId(text(0));
    case 'isUserInVoice':
      return host.isUserInVoice(text(0), text(1));
    case 'getProfiles': {
      const userIds = object(1);
      if (!Array.isArray(userIds)) throw new TypeError(`${method}: argument 2 must be an array`);
      return host.getProfiles(text(0), userIds as string[]);
    }
    case 'progression.settleRound':
      // settleGameRound() checks every field itself.
      return host.progression.settleRound(object(0) as Parameters<GameHostContext['progression']['settleRound']>[0]);
    case 'progression.readRanking':
      return host.progression.readRanking(text(0), text(1), object(2) as { limit: number; offset: number });
    case 'notifyChannel':
      return host.notifyChannel(text(0), text(1), typeof args[2] === 'boolean' ? args[2] : undefined);
    case 'log.info':
    case 'log.warn':
    case 'log.error': {
      const level = method.slice('log.'.length) as 'info' | 'warn' | 'error';
      const meta = typeof args[1] === 'object' && args[1] !== null ? (args[1] as Record<string, unknown>) : undefined;
      return host.log[level](text(0).slice(0, 1000), meta);
    }
    default:
      throw new Error(`Unknown host method "${method}"`);
  }
}

/** The routes tell errors apart by class and message, so both survive the trip. */
function fromWireError({ name, message }: WireError): Error {
  if (name === 'GameProgressionError') return new GameProgressionError(message);
  const error = new Error(message);
  error.name = name;
  return error;
}

interface PendingCall {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

/** Runs a plugin version in a Node process of its own. */
export async function startPluginProcess(
  spec: PluginStartSpec,
  limits: PluginProcessLimits,
): Promise<PluginRunner> {
  const { gameId, version, host } = spec;
  const callTimeoutMs = limits.callTimeoutMs ?? CALL_TIMEOUT_MS;
  // The permission model compares real paths.
  const [childEntry, dir, entry] = await Promise.all([
    fs.realpath(CHILD_ENTRY),
    fs.realpath(spec.dir),
    fs.realpath(spec.serverPath),
  ]);

  const child = spawn(
    process.execPath,
    [
      '--permission',
      `--allow-fs-read=${childEntry}`,
      `--allow-fs-read=${path.join(dir, '*')}`,
      `--max-old-space-size=${limits.memoryMb}`,
      '--disable-sigusr1',
      '--no-warnings',
      childEntry,
      PLUGIN_CHILD_FLAG,
    ],
    {
      cwd: path.parse(os.tmpdir()).root,
      env: childEnvironment(),
      // Console output of a plugin goes nowhere; host.log is its way to the server log.
      stdio: ['pipe', 'ignore', 'ignore', 'pipe', 'pipe'],
      windowsHide: true,
    },
  );
  const requests = child.stdin as Writable;
  const messages = child.stdio[3] as Readable;
  const replies = child.stdio[4] as Writable;
  // A write to a process that just ended fails; its exit is what gets handled.
  for (const stream of [requests, messages, replies]) stream.on('error', () => {});

  const pending = new Map<number, PendingCall>();
  let nextId = 1;
  let phase: 'starting' | 'running' | 'disposing' | 'ended' = 'starting';
  let reason: string | null = null;
  let onReady: (() => void) | null = null;
  let onStartFailed: ((error: Error) => void) | null = null;

  const kill = (why: string): void => {
    reason ??= why;
    child.kill('SIGKILL');
  };

  /** Like setTimeout, but not fooled by a pause of this process itself. */
  const startTimer = (call: { timer: ReturnType<typeof setTimeout> | null }, ms: number, onTimeout: () => void) => {
    const due = performance.now() + ms;
    call.timer = setTimeout(() => {
      if (performance.now() - due > LATE_TIMER_MS) startTimer(call, ms, onTimeout);
      else onTimeout();
    }, ms);
  };

  const ended = new Promise<void>((resolve) => {
    const finish = (why: string): void => {
      if (phase === 'ended') return;
      const before = phase;
      phase = 'ended';
      const message = reason ?? why;
      for (const call of pending.values()) {
        clearTimeout(call.timer);
        call.reject(new GamePluginError('game_crashed', `Game "${gameId}" stopped: ${message}`, 503));
      }
      pending.clear();
      if (before === 'starting') onStartFailed?.(new Error(message));
      if (before === 'running') spec.onExit(message);
      resolve();
    };
    child.on('error', (err) => finish(err.message));
    // `close` comes after the last message was read, `exit` may not.
    child.on('close', (code, signal) => finish(`process ended (${signal ?? `code ${code}`})`));
  });

  const handleMessage = (message: PluginMessage): void => {
    switch (message.type) {
      case 'ready':
        if (phase === 'starting') {
          phase = 'running';
          onReady?.();
        }
        return;
      case 'failed':
        reason ??= String(message.message).slice(0, 1000);
        return;
      case 'cast':
        try {
          runHostCall(host, message.method, message.args);
        } catch (err) {
          host.log.warn(`Plugin "${gameId}" made an invalid host call`, {
            gameId,
            version,
            error: errorMessage(err),
          });
        }
        return;
      case 'call': {
        let reply: HostReply;
        try {
          reply = { ok: true, value: runHostCall(host, message.method, message.args) };
        } catch (err) {
          reply = { ok: false, error: toWireError(err) };
        }
        replies.write(encodeFrame(reply));
        return;
      }
      case 'result': {
        const call = pending.get(message.id);
        if (!call) return;
        pending.delete(message.id);
        clearTimeout(call.timer);
        if (message.ok) call.resolve(message.value);
        else call.reject(fromWireError(message.error));
        if (message.rss > (limits.memoryMb + MEMORY_OVERHEAD_MB) * 1024 * 1024) kill('memory limit exceeded');
        return;
      }
      default:
        throw new Error('Unknown message');
    }
  };

  const parser = new FrameParser();
  messages.on('data', (chunk: Buffer) => {
    if (reason !== null) return;
    try {
      for (const message of parser.push(chunk)) handleMessage(message as PluginMessage);
    } catch (err) {
      kill(`invalid message (${errorMessage(err)})`);
    }
  });

  const call = (op: PluginRequest['op'], args: unknown[]): Promise<unknown> => {
    if (phase !== 'running' && phase !== 'disposing') {
      return Promise.reject(new GamePluginError('game_crashed', `Game "${gameId}" is not running`, 503));
    }
    return new Promise((resolve, reject) => {
      const id = nextId++;
      const frame = encodeFrame({ id, op, args } satisfies PluginRequest);
      const entryCall = { resolve, reject, timer: null as unknown as PendingCall['timer'] };
      startTimer(entryCall, callTimeoutMs, () => kill(`no answer in ${callTimeoutMs / 1000} seconds`));
      pending.set(id, entryCall);
      requests.write(frame);
    });
  };

  await new Promise<void>((resolve, reject) => {
    const start = { timer: null as ReturnType<typeof setTimeout> | null };
    startTimer(start, START_TIMEOUT_MS, () => kill('start took too long'));
    const settle = (done: () => void) => () => {
      if (start.timer) clearTimeout(start.timer);
      done();
    };
    onReady = settle(resolve);
    onStartFailed = (error) => settle(() => reject(error))();
    requests.write(encodeFrame({ gameId, version, entryUrl: pathToFileURL(entry).href } satisfies PluginInit));
  });

  return {
    stopWhenIdle: true,
    createRoom: async (...args) => {
      const created = (await call('createRoom', args)) as { roomId?: unknown; result?: unknown } | null;
      if (typeof created?.roomId !== 'string') throw new Error(`Game "${gameId}" returned no room id`);
      return { roomId: created.roomId, result: created.result };
    },
    getState: (...args) => call('getState', args),
    handleCommand: (...args) => call('handleCommand', args),
    listRooms: async (channelId) => {
      const rooms = await call('listRooms', [channelId]);
      return Array.isArray(rooms) ? (rooms as GameRoomSummary[]) : [];
    },
    status: async (channelIds, runTick) => (await call('status', [channelIds, runTick])) as PluginStatus,
    dispose: async () => {
      if (phase === 'running') {
        phase = 'disposing';
        call('dispose', []).catch(() => {});
        requests.end();
        const timer = setTimeout(() => kill('did not stop in time'), DISPOSE_TIMEOUT_MS);
        await ended;
        clearTimeout(timer);
      }
      await ended;
    },
  };
}
