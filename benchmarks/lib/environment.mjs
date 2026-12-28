// Where numbers were taken. No name of a computer or of a person is in it.
import { execFileSync } from 'node:child_process';
import os from 'node:os';
import { ROOT } from './programs.mjs';
import { round } from './numbers.mjs';

function answer(program, ...args) {
  try {
    return execFileSync(program, args, { cwd: ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim() || null;
  } catch {
    return null;
  }
}

const powershell = (command) => answer('powershell.exe', '-NoProfile', '-Command', command);
const lines = (text) => text?.split(/\r?\n/).map((line) => line.trim()).filter(Boolean) ?? null;

function devices() {
  if (process.platform === 'win32') {
    return {
      gpu: lines(powershell('Get-CimInstance Win32_VideoController | ForEach-Object { "$($_.Name), driver $($_.DriverVersion)" }')),
      disk: lines(powershell('Get-PhysicalDisk | ForEach-Object { "$($_.FriendlyName), $($_.MediaType)" }')),
    };
  }
  return {
    gpu: lines(answer('sh', '-c', 'lspci | grep -iE "vga|3d" | cut -d: -f3-')),
    disk: lines(answer('lsblk', '-dno', 'MODEL,ROTA')),
  };
}

export function describeEnvironment(more = {}) {
  return {
    commit: process.env.BENCH_COMMIT ?? answer('git', 'rev-parse', '--short', 'HEAD'),
    isChanged: Boolean(answer('git', 'status', '--porcelain', '--untracked-files=no')),
    build: 'release',
    node: process.version,
    system: `${os.type()} ${os.release()} ${os.arch()}`,
    processor: `${os.cpus()[0]?.model.trim()}, ${os.cpus().length} threads`,
    memoryGiB: round(os.totalmem() / 2 ** 30, 1),
    ...devices(),
    network: 'loopback of one computer',
    ...more,
  };
}

/** How busy the whole computer is from now until the returned function is called, in percent. */
export function watchComputer() {
  const read = () => os.cpus().map(({ times }) => times).reduce((sum, times) => {
    const total = Object.values(times).reduce((all, time) => all + time, 0);
    return { idle: sum.idle + times.idle, total: sum.total + total };
  }, { idle: 0, total: 0 });
  const before = read();
  return () => {
    const after = read();
    return round(100 * (1 - (after.idle - before.idle) / (after.total - before.total)), 1);
  };
}
