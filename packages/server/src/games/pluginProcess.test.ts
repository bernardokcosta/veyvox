import { spawn } from 'node:child_process';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { GameProgressionError } from './gameProgression.js';
import { encodeFrame, readFrameSync, writeAllSync, type SyncIo } from './pluginChild.js';
import { startPluginProcess, type PluginProcessLimits } from './pluginProcess.js';
import type { PluginRunner } from './pluginRunner.js';
import type { GameHostContext } from './pluginTypes.js';

// Each test starts real Node processes, which a busy machine does slowly.
vi.setConfig({ testTimeout: 20_000 });

/** A plugin whose `handleCommand` runs the case named by the command. */
const PLUGIN_SOURCE = `
export function createGamePlugin(host) {
  const hoard = [];
  const cases = {
    pid: () => process.pid,
    env: () => Object.keys(process.env),
    reach: async (body) => {
      const tried = {};
      for (const name of ['node:fs', 'fs/promises', 'node:child_process', 'node:net', 'node:worker_threads', 'node:module', 'node:vm', 'node:sqlite']) {
        tried[name] = await import(name).then(() => 'open', (error) => error.message);
      }
      tried.outside = await import(body.outside).then(() => 'open', (error) => error.code ?? error.message);
      tried.globals = ['fetch', 'WebSocket'].filter((name) => globalThis[name] !== undefined);
      tried.process = ['kill', '_kill', '_debugProcess', 'binding', 'dlopen', 'getBuiltinModule'].filter((name) => process[name] !== undefined);
      tried.crypto = await import('node:crypto').then((m) => typeof m.randomUUID());
      return tried;
    },
    sync: (body) => {
      let sum = 0;
      for (let i = 0; i < body.times; i += 1) sum += host.getChannelSpaceId('c' + i).length;
      const profiles = host.getProfiles('space', ['a', 'b']);
      return { sum, size: profiles.a.displayName.length, inVoice: host.isUserInVoice('voice', 'a') };
    },
    settle: () => host.progression.settleRound({ roundId: 'r' }),
    caught: () => { try { host.progression.settleRound({}); } catch (error) { return [error instanceof Error, error.name, error.message]; } },
    refuse: () => { const error = new Error('juno_stale'); error.name = 'JunoError'; throw error; },
    notify: () => { host.notifyChannel('voice', 'room'); host.notifyChannel('voice', 'room', true); host.log.info('hi', { big: 1n }); return null; },
    loop: () => { for (;;); },
    later: () => { setTimeout(() => { throw new Error('late failure'); }, 5); return 'scheduled'; },
    promise: () => { void Promise.reject(new Error('forgotten')); return 'scheduled'; },
    heap: () => { for (;;) hoard.push(new Array(1000).fill(hoard.length)); },
    buffers: () => { hoard.push(Buffer.alloc(400 * 1024 * 1024, 1)); return hoard.length; },
    echo: (body) => body.text,
  };
  return {
    createRoom: () => ({ roomId: 'room', result: undefined }),
    getState: () => null,
    handleCommand: (roomId, channelId, userId, body) => cases[body.run](body),
    listRooms: () => [],
    tick() {},
    dispose() {},
  };
}
`;

describe('plugin process', () => {
  let dir: string;
  let host: GameHostContext;
  let onExit: ReturnType<typeof vi.fn<(reason: string) => void>>;
  let runners: PluginRunner[];

  beforeEach(async () => {
    // Spaces, accents and a comma: all of these occur in real data directories.
    dir = await fs.mkdtemp(path.join(os.tmpdir(), 'veyvox jogo é, '));
    await fs.mkdir(path.join(dir, 'game'));
    await fs.writeFile(path.join(dir, 'game', 'server.mjs'), PLUGIN_SOURCE);
    await fs.writeFile(path.join(dir, 'secret.mjs'), 'export default "secret";');
    onExit = vi.fn<(reason: string) => void>();
    runners = [];
    host = {
      gameId: 'demo',
      version: '1.0.0',
      getChannelSpaceId: () => 'space',
      isUserInVoice: () => true,
      notifyChannel: vi.fn(),
      getProfiles: () => ({
        a: {
          userId: 'a',
          username: 'a',
          displayName: 'é'.repeat(300_000),
          nickname: null,
          avatarUrl: null,
          avatarColor: '',
        },
      }),
      progression: {
        settleRound: () => {
          throw new GameProgressionError('Invalid roundId');
        },
        readRanking: () => {
          throw new Error('unused');
        },
      },
      log: { info: vi.fn(), warn: vi.fn(), error: vi.fn() },
    };
  });

  afterEach(async () => {
    await Promise.all(runners.map((runner) => runner.dispose()));
    await fs.rm(dir, { recursive: true, force: true });
  });

  async function start(limits: Partial<PluginProcessLimits> = {}) {
    const runner = await startPluginProcess(
      {
        gameId: 'demo',
        version: '1.0.0',
        dir: path.join(dir, 'game'),
        serverPath: path.join(dir, 'game', 'server.mjs'),
        host,
        onExit,
      },
      { memoryMb: 64, ...limits },
    );
    runners.push(runner);
    const run = (name: string, extra: Record<string, unknown> = {}) =>
      runner.handleCommand('room', 'voice', 'a', { run: name, ...extra }, {});
    return { runner, run };
  }

  it('answers synchronous host calls, also ones larger than a pipe buffer', async () => {
    const { run } = await start();
    expect(await run('sync', { times: 1000 })).toEqual({ sum: 5000, size: 300_000, inVoice: true });
    const text = 'ü'.repeat(500_000);
    expect(await run('echo', { text })).toBe(text);
  });

  it('keeps what the routes read from an error, in both directions', async () => {
    const { run } = await start();
    await expect(run('refuse')).rejects.toMatchObject({ name: 'JunoError', message: 'juno_stale' });
    await expect(run('settle')).rejects.toBeInstanceOf(GameProgressionError);
    expect(await run('caught')).toEqual([true, 'GameProgressionError', 'Invalid roundId']);
    await run('notify');
    expect(host.notifyChannel).toHaveBeenNthCalledWith(1, 'voice', 'room', undefined);
    expect(host.notifyChannel).toHaveBeenNthCalledWith(2, 'voice', 'room', true);
    expect(host.log.info).toHaveBeenCalledWith('hi', undefined);
  });

  it('gives the plugin no environment, files, network, processes or threads', async () => {
    const { run } = await start();
    const env = (await run('env')) as string[];
    expect(process.env.JWT_SECRET).toBeTruthy();
    // Windows adds a fixed set of system variables to every process.
    const system = /^(HOMEDRIVE|HOMEPATH|LOGONSERVER|PATH|SYSTEMDRIVE|SYSTEMROOT|TEMP|USERDOMAIN|USERNAME|USERPROFILE|WINDIR)$/i;
    expect(env.filter((key) => !system.test(key) && key !== 'TZ')).toEqual(['NODE_ENV']);

    const reach = (await run('reach', { outside: pathToFileURL(path.join(dir, 'secret.mjs')).href })) as Record<
      string,
      unknown
    >;
    for (const [name, outcome] of Object.entries(reach)) {
      if (/fs|child|net|worker|module|vm|sqlite/.test(name)) expect(outcome, name).toMatch(/may not import/);
    }
    expect(reach.outside).toBe('ERR_ACCESS_DENIED');
    expect(reach.globals).toEqual([]);
    expect(reach.process).toEqual([]);
    expect(reach.crypto).toBe('string');
  });

  it('kills a plugin stuck in a loop while this process stays responsive', async () => {
    const { run } = await start({ callTimeoutMs: 400 });
    let beats = 0;
    const heart = setInterval(() => (beats += 1), 20);
    await expect(run('loop')).rejects.toMatchObject({ code: 'game_crashed', statusCode: 503 });
    clearInterval(heart);
    expect(beats).toBeGreaterThan(5);
    expect(onExit).toHaveBeenCalledExactlyOnceWith('no answer in 0.4 seconds');
    await expect(run('pid')).rejects.toMatchObject({ code: 'game_crashed' });
  });

  it('survives a plugin that uses up its memory', async () => {
    const heap = await start({ callTimeoutMs: 30_000 });
    await expect(heap.run('heap')).rejects.toMatchObject({ code: 'game_crashed' });

    // Buffers are outside the heap limit; the resident size catches them.
    const buffers = await start();
    expect(await buffers.run('buffers')).toBe(1);
    await vi.waitFor(() => expect(onExit).toHaveBeenCalledWith('memory limit exceeded'));
  });

  it.each([
    ['later', 'late failure'],
    ['promise', 'forgotten'],
  ])('reports an error thrown outside a call (%s)', async (name, message) => {
    const { run } = await start();
    expect(await run(name)).toBe('scheduled');
    await vi.waitFor(() => expect(onExit).toHaveBeenCalledExactlyOnceWith(message));
  });

  it('refuses a plugin that does not load, with the reason', async () => {
    await fs.writeFile(path.join(dir, 'game', 'server.mjs'), 'export const nothing = 1;');
    await expect(start()).rejects.toThrow(/must export createGamePlugin/);
    await fs.writeFile(path.join(dir, 'game', 'server.mjs'), "import 'node:fs'; export function createGamePlugin() {}");
    await expect(start()).rejects.toThrow(/may not import "node:fs"/);
    expect(onExit).not.toHaveBeenCalled();
  });

  it('ends with dispose, without counting as a crash', async () => {
    const { runner, run } = await start();
    const pid = (await run('pid')) as number;
    await runner.dispose();
    expect(isAlive(pid)).toBe(false);
    expect(onExit).not.toHaveBeenCalled();
  });

  it('does not outlive a server that was killed', async () => {
    const serverRoot = fileURLToPath(new URL('../../', import.meta.url));
    const script = path.join(dir, 'parent.mts');
    await fs.writeFile(
      script,
      `import { startPluginProcess } from ${JSON.stringify(new URL('./pluginProcess.ts', import.meta.url).href)};
const noop = () => {};
const runner = await startPluginProcess({
  gameId: 'demo', version: '1.0.0', dir: ${JSON.stringify(path.join(dir, 'game'))},
  serverPath: ${JSON.stringify(path.join(dir, 'game', 'server.mjs'))}, onExit: noop,
  host: { gameId: 'demo', version: '1.0.0', log: { info: noop, warn: noop, error: noop } } as never,
}, { memoryMb: 64 });
process.stdout.write(String(await runner.handleCommand('r', 'c', 'u', { run: 'pid' }, {})));
setInterval(noop, 1000);
`,
    );
    const parent = spawn(process.execPath, ['--import', 'tsx/esm', script], {
      cwd: serverRoot,
      env: { ...process.env, NODE_ENV: 'test' },
      stdio: ['ignore', 'pipe', 'inherit'],
    });
    const pid = await new Promise<number>((resolve, reject) => {
      parent.stdout.once('data', (chunk: Buffer) => resolve(Number(chunk.toString())));
      parent.once('exit', () => reject(new Error('parent ended early')));
    });
    expect(isAlive(pid)).toBe(true);
    parent.kill('SIGKILL');
    await vi.waitFor(() => expect(isAlive(pid)).toBe(false), { timeout: 5000 });
  }, 30_000);
});

function isAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

describe('synchronous channel on a non-blocking pipe', () => {
  /** A descriptor that answers EAGAIN before every byte or two it moves. */
  function flakyIo(incoming: Buffer): SyncIo & { written: Buffer[] } {
    let ready = false;
    let offset = 0;
    const gate = () => {
      ready = !ready;
      if (ready) throw Object.assign(new Error('try again'), { code: 'EAGAIN' });
    };
    const written: Buffer[] = [];
    return {
      written,
      readSync: (_fd, buffer, at, length) => {
        gate();
        const count = Math.min(2, length, incoming.byteLength - offset);
        incoming.copy(buffer, at, offset, offset + count);
        offset += count;
        return count;
      },
      writeSync: (_fd, buffer, at, length) => {
        gate();
        const count = Math.min(2, length);
        written.push(Buffer.from(buffer.subarray(at, at + count)));
        return count;
      },
    };
  }

  it('waits and goes on after EAGAIN, partial reads and partial writes', () => {
    const frame = encodeFrame({ ok: true, value: 'é' });
    const io = flakyIo(frame);
    expect(readFrameSync(io, 4)).toEqual({ ok: true, value: 'é' });
    writeAllSync(io, 3, frame);
    expect(Buffer.concat(io.written)).toEqual(frame);
  });

  it('stops at the end of the stream instead of waiting for ever', () => {
    expect(() => readFrameSync(flakyIo(Buffer.alloc(2)), 4)).toThrow(/closed/);
  });
});
