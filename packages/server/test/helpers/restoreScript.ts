import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const serverDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');

/** On Windows plain `bash` is WSL, which has none of this checkout's tools; Git ships the right one. */
export const bash = process.platform === 'win32'
  ? ['C:/Program Files/Git/bin/bash.exe'].find(candidate => fs.existsSync(candidate))
  : 'bash';

/**
 * Stands in for `docker`. It runs what restore.sh would run in the containers,
 * on this machine, with the container's data path replaced by the test's.
 */
const DOCKER_STUB = `#!/usr/bin/env bash
set -euo pipefail
echo "$1 $2" >> "$STUB_LOG"
case "$1 $2" in
  "compose stop"|"compose start") ;;
  "compose run")
    while [[ "$1" != "-e" ]]; do shift; done
    code="\${2//\\/app\\/data/$STUB_DATA}"
    cd "$STUB_SERVER_DIR"
    exec "$STUB_NODE" -e "$code" "$3"
    ;;
  "run --rm")
    while [[ "$1" != "-c" ]]; do shift; done
    code="\${2//cd \\/data/cd "$STUB_DATA"}"
    shift 2
    exec sh -c "\${STUB_BEFORE_SWAP:-} $code" "$@"
    ;;
  *) echo "unexpected docker call: $*" >&2; exit 64 ;;
esac
`;

export interface RestoreRun { status: number | null; output: string; dockerCalls: string[] }

/** Lay out an install directory (restore.sh next to data/) in an empty directory. */
export function prepareInstall(root: string): { dataDir: string; backupDir: string } {
  const dataDir = path.join(root, 'data');
  const backupDir = path.join(dataDir, 'backups');
  fs.mkdirSync(backupDir, { recursive: true });
  fs.mkdirSync(path.join(root, 'bin'));
  // A Windows checkout may hold the script with CRLF, which bash rejects.
  const script = fs.readFileSync(path.resolve(serverDir, '../../restore.sh'), 'utf8').replace(/\r\n/g, '\n');
  fs.writeFileSync(path.join(root, 'restore.sh'), script, { mode: 0o755 });
  fs.writeFileSync(path.join(root, 'bin', 'docker'), DOCKER_STUB, { mode: 0o755 });
  return { dataDir, backupDir };
}

/** Run the real restore.sh. `beforeSwap` is shell code put in front of the in-container swap. */
export function runRestore(root: string, snapshot: string, options: { answer?: string; beforeSwap?: string } = {}): RestoreRun {
  if (!bash) throw new Error('bash is not available');
  const log = path.join(root, 'docker.log');
  fs.rmSync(log, { force: true });
  const slashes = (value: string): string => value.replace(/\\/g, '/');
  const result = spawnSync(bash, [slashes(path.join(root, 'restore.sh')), snapshot], {
    encoding: 'utf8',
    input: options.answer ?? 'y\n',
    env: {
      ...process.env,
      PATH: `${path.join(root, 'bin')}${path.delimiter}${process.env.PATH ?? ''}`,
      STUB_LOG: slashes(log),
      STUB_DATA: slashes(path.join(root, 'data')),
      STUB_SERVER_DIR: slashes(serverDir),
      STUB_NODE: slashes(process.execPath),
      STUB_BEFORE_SWAP: options.beforeSwap ?? '',
      // Git's bash must not rewrite the container paths in the arguments.
      MSYS_NO_PATHCONV: '1',
      MSYS2_ARG_CONV_EXCL: '*',
    },
  });
  if (result.error) throw result.error;
  return {
    status: result.status,
    output: `${result.stdout}${result.stderr}`,
    dockerCalls: fs.existsSync(log) ? fs.readFileSync(log, 'utf8').trim().split(/\r?\n/) : [],
  };
}
