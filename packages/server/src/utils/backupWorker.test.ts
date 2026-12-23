import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

type Finished = (err: Error | null, stdout: string, stderr: string) => void;

const { execFile, kill, pruneSnapshots, runOffsite, state } = vi.hoisted(() => ({
  execFile: vi.fn(),
  kill: vi.fn(),
  pruneSnapshots: vi.fn(),
  runOffsite: vi.fn(),
  state: { disabled: false },
}));

vi.mock('node:child_process', () => ({ execFile }));
vi.mock('./backup.js', () => ({ pruneSnapshots, runOffsite, listSnapshots: () => [] }));
vi.mock('../config.js', () => ({
  config: { backup: { get disabled() { return state.disabled; }, intervalHours: 1 } },
}));

import { startBackupWorker, stopBackupWorker } from './backupWorker.js';

const HOUR = 60 * 60 * 1000;
/** Report the end of the nth child, as execFile does. */
function finish(call: number, ...result: Parameters<Finished>): void {
  (execFile.mock.calls[call]?.[3] as Finished)(...result);
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  execFile.mockImplementation(() => ({ kill }));
  vi.spyOn(console, 'error').mockImplementation(() => {});
  state.disabled = false;
});
afterEach(() => { stopBackupWorker(); vi.restoreAllMocks(); vi.useRealTimers(); });

describe('backupWorker', () => {
  it('snapshots in a child process on each tick, then prunes and replicates', () => {
    startBackupWorker();
    vi.advanceTimersByTime(HOUR);
    const [command, args] = execFile.mock.calls[0] as [string, string[]];
    expect(command).toBe(process.execPath);
    expect(args.slice(0, -2)).toEqual(process.execArgv);
    expect(args.at(-2)).toMatch(/[\\/]scripts[\\/]snapshot\.ts$/);
    expect(args.at(-1)).toBe('scheduled');
    expect(pruneSnapshots).not.toHaveBeenCalled();

    finish(0, null, 'noise\nScheduled snapshot written: /data/backups/a b-scheduled.db\n', '');
    expect(pruneSnapshots).toHaveBeenCalledOnce();
    expect(runOffsite).toHaveBeenCalledExactlyOnceWith('/data/backups/a b-scheduled.db');
  });

  it('never overlaps, keeps older snapshots after a failure, and tries again', () => {
    startBackupWorker();
    vi.advanceTimersByTime(2 * HOUR);
    expect(execFile).toHaveBeenCalledTimes(1);

    finish(0, new Error('exit 1'), '', 'database or disk is full');
    expect(console.error).toHaveBeenLastCalledWith('[backup] scheduled snapshot failed: database or disk is full');
    expect(pruneSnapshots).not.toHaveBeenCalled();
    expect(runOffsite).not.toHaveBeenCalled();

    vi.advanceTimersByTime(HOUR);
    expect(execFile).toHaveBeenCalledTimes(2);
  });

  it('stops a running child with the server', () => {
    startBackupWorker();
    vi.advanceTimersByTime(HOUR);
    stopBackupWorker();
    expect(kill).toHaveBeenCalledOnce();
    finish(0, new Error('killed'), '', '');
    expect(console.error).not.toHaveBeenCalled();
  });

  it('does nothing when disabled', () => {
    state.disabled = true;
    startBackupWorker();
    vi.advanceTimersByTime(HOUR);
    expect(execFile).not.toHaveBeenCalled();
  });
});
