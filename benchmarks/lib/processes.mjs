// What programs use of the computer.
import { execFile } from 'node:child_process';
import fs from 'node:fs';
import { promisify } from 'node:util';
import { round } from './numbers.mjs';
import { besideMedia } from './programs.mjs';

const run = promisify(execFile);
const MIB = 2 ** 20;
/** What Linux counts processor time in, on every computer that Veyvox runs on. */
const TICKS_PER_SECOND = 100;

/** Reads `/proc/<pid>/stat` and the line of `/proc/<pid>/status` about memory. */
export function readProc(stat, status) {
  // The name in brackets may hold anything, spaces and brackets too.
  const fields = stat.slice(stat.lastIndexOf(')') + 2).split(' ');
  const [user, system] = [Number(fields[11]), Number(fields[12])];
  return { cpuSeconds: (user + system) / TICKS_PER_SECOND, memoryMiB: Number(/VmRSS:\s*(\d+) kB/.exec(status)?.[1] ?? 0) * 1024 / MIB };
}

/** A program that runs here. */
export async function readProcess(pid) {
  if (process.platform === 'win32') {
    const { stdout } = await run('powershell.exe', ['-NoProfile', '-Command',
      `$p = Get-Process -Id ${pid}; [string]::Format([cultureinfo]::InvariantCulture, "{0} {1}", $p.TotalProcessorTime.TotalSeconds, $p.WorkingSet64)`]);
    const [cpuSeconds, bytes] = stdout.trim().split(' ').map(Number);
    return { cpuSeconds, memoryMiB: bytes / MIB };
  }
  return readProc(fs.readFileSync(`/proc/${pid}/stat`, 'utf8'), fs.readFileSync(`/proc/${pid}/status`, 'utf8'));
}

/** The programs that carry calls, by the UDP port each listens on: `Map { 50000 => pid }`. */
export async function findMedia(ports) {
  const answer = await besideMedia(`ss -Hulnp '( ${ports.map((port) => `sport = :${port}`).join(' or ')} )'`);
  const found = answer.split('\n').map((line) => /:(\d+)\s.*pid=(\d+)/.exec(line)).filter(Boolean);
  return new Map(found.map(([, port, pid]) => [Number(port), Number(pid)]));
}

/** `{ <pid>: { cpuSeconds, memoryMiB } }` of programs that run where the media program runs. */
export async function readMediaProcesses(pids) {
  const all = [...new Set(pids)];
  if (all.length === 0) return {};
  const answer = await besideMedia(all.map((pid) => `cat /proc/${pid}/stat; grep VmRSS /proc/${pid}/status`).join('; '));
  const text = answer.trim().split('\n');
  return Object.fromEntries(all.map((pid, index) => [pid, readProc(text[2 * index], text[2 * index + 1])]));
}

/** How many processor cores were used between two readings, and the memory at the end. */
export function used(before, after, seconds) {
  return { cores: round((after.cpuSeconds - before.cpuSeconds) / seconds, 3), memoryMiB: round(after.memoryMiB, 1) };
}
