// An instance in a directory of its own, with a Docker that is only played, for the tests
// of install.sh, update.sh, backup.sh and restore.sh.

import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const ROOT = path.resolve(import.meta.dirname, '../..');
const FIXTURES = import.meta.dirname;

export const OLD_IMAGE = 'ghcr.io/bernardokcosta/backspace:latest';
export const IMAGE = 'ghcr.io/bernardokcosta/veyvox:latest';

/** What an instance has of this version. */
const FILES = [
  'install.sh', 'update.sh', 'backup.sh', 'restore.sh', 'docker-compose.yml',
  'docker-compose.proxy.yml', 'scripts/ops/common.sh', 'scripts/ops/from-1.x.sh',
  'scripts/ops/updater.sh',
];

/** Plays GitHub, which is asked for nothing but releases. */
const CURL = `#!/usr/bin/env bash
case "\${*: -1}" in
  */releases/latest) cat "$FAKE_LATEST" ;;
  */releases\\?*)    cat "$FAKE_RELEASES" ;;
  *) exit 22 ;;
esac
`;

const OLD_COMPOSE = `services:
  backspace:
    image: \${BACKSPACE_IMAGE:-ghcr.io/bernardokcosta/backspace}:\${BACKSPACE_IMAGE_TAG:-latest}
  livekit:
    image: livekit/livekit-server:v1
`;

/** What install.sh of 1.18 wrote, and a line that somebody added. */
export const OLD_ENV = `# Veyvox Configuration
DOMAIN=chat.example.com
DEPLOY_MODE=allinone
PORT=3000
HOST=0.0.0.0
JWT_SECRET=${'s'.repeat(32)}
REGISTRATION_OPEN=false

# LiveKit Voice/Video
LIVEKIT_URL=wss://chat.example.com/livekit
LIVEKIT_API_KEY=key
LIVEKIT_API_SECRET=secret
COMPOSE_PROFILES=voice,extra

BACKSPACE_SOURCE_URL=https://example.com/fork?a=1&b=$HOME
BACKSPACE_INSTALL_CHANNEL=prebuilt
`;

export class Instance {
  constructor(state) {
    this.base = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-ops-'));
    this.dir = path.join(this.base, 'instance');
    this.stateFile = path.join(this.base, 'state.json');
    fs.mkdirSync(path.join(this.dir, 'data/uploads'), { recursive: true });
    fs.mkdirSync(path.join(this.base, 'bin'));
    this.publish([]);
    this.program('curl', CURL);
    this.program('docker', fs.readFileSync(path.join(FIXTURES, 'docker'), 'utf8').replaceAll('\r\n', '\n'));

    this.state = {
      images: {
        'sha256:old': { program: 'legacy', version: '1.18.7' },
        'sha256:new': { program: 'current', version: '2.0.0' },
      },
      registry: { [OLD_IMAGE]: 'sha256:old', [IMAGE]: 'sha256:new' },
      tags: {}, containers: {}, changes: [], failing: [], powerOutAfter: 0,
      volumes: path.join(this.base, 'volumes'),
      ...state,
    };
  }

  /** One of 1.18.7 that runs, in a checkout whose remote has this version already. */
  static of1x({ env = OLD_ENV, database = ['legacy', 'one'] } = {}) {
    const instance = new Instance({});
    const { base, dir } = instance;
    instance.write('.env', env);
    instance.write('data/backspace.db', `${database.join('\n')}\n`);
    const container = { project: 'instance', state: 'running', health: 'healthy', restarts: 0 };
    instance.change({
      tags: { [OLD_IMAGE]: 'sha256:old' },
      containers: {
        backspace: { ...container, image: 'sha256:old', data: path.join(dir, 'data') },
        livekit: { ...container, image: 'sha256:livekit' },
        caddy: { ...container, image: 'sha256:caddy' },
      },
    });

    const origin = path.join(base, 'origin');
    fs.mkdirSync(origin);
    git(origin, 'init', '--quiet', '--initial-branch=master');
    fs.writeFileSync(path.join(origin, '.gitignore'), '.env\n.env.*\ndata/\n');
    fs.writeFileSync(path.join(origin, 'docker-compose.yml'), OLD_COMPOSE);
    fs.writeFileSync(path.join(origin, 'backup.sh'), '#!/usr/bin/env bash\nexit 1\n', { mode: 0o755 });
    fs.copyFileSync(path.join(FIXTURES, 'update-1.18.7.sh'), path.join(origin, 'update.sh'));
    fs.chmodSync(path.join(origin, 'update.sh'), 0o755);
    commit(origin, '1.18.7');
    git(dir, 'init', '--quiet', '--initial-branch=master');
    git(dir, 'config', 'core.autocrlf', 'false');
    git(dir, 'remote', 'add', 'origin', origin);
    git(dir, 'pull', '--quiet', 'origin', 'master');
    git(dir, 'branch', '--quiet', '--set-upstream-to=origin/master');

    copyFiles(origin);
    commit(origin, 'this version');
    return instance;
  }

  /** One of this version that runs. */
  static current({ env = 'DOMAIN=chat.example.com\nVEYVOX_INSTALL_CHANNEL=prebuilt\n' } = {}) {
    const instance = new Instance({});
    copyFiles(instance.dir);
    instance.write('.env', env);
    instance.write('data/veyvox.db', 'current\none\n');
    instance.change({
      tags: { [IMAGE]: 'sha256:new' },
      containers: {
        veyvox: {
          image: 'sha256:new', project: 'instance', state: 'running', health: 'healthy',
          restarts: 0, data: path.join(instance.dir, 'data'),
        },
      },
    });
    return instance;
  }

  /** A directory with the files of this version and nothing else. */
  static empty() {
    const instance = new Instance({});
    copyFiles(instance.dir);
    return instance;
  }

  /** What GitHub knows of, the newest first. */
  publish(versions) {
    const releases = versions.map((version) => ({ tag_name: `v${version}`, prerelease: version.includes('-') }));
    const latest = releases.find(({ prerelease }) => !prerelease) ?? {};
    fs.writeFileSync(path.join(this.base, 'latest.json'), JSON.stringify(latest, null, 2));
    fs.writeFileSync(path.join(this.base, 'releases.json'), JSON.stringify(releases, null, 2));
  }

  /**
   * One that runs a version that is not finished: it has the files of that version, and names
   * it in .env. There are `newer` versions, each with an image and a tag, the last on master.
   */
  static early(version, newer = []) {
    const instance = Instance.current({ env: `DOMAIN=chat.example.com\nVEYVOX_IMAGE_TAG=${version}\n` });
    const { base, dir } = instance;
    const origin = path.join(base, 'origin');
    fs.mkdirSync(origin);
    git(origin, 'init', '--quiet', '--initial-branch=master');
    fs.writeFileSync(path.join(origin, '.gitignore'), '.env\ndata/\nupdater/\n');
    copyFiles(origin);
    const [images, registry] = [{ ...instance.state.images }, {}];
    for (const each of [version, ...newer]) {
      fs.writeFileSync(path.join(origin, 'VERSION'), each);
      commit(origin, each);
      git(origin, 'tag', `v${each}`);
      images[`sha256:${each}`] = { program: 'current', version: each };
      registry[imageOf(each)] = `sha256:${each}`;
    }
    git(dir, 'init', '--quiet', '--initial-branch=master');
    git(dir, 'config', 'core.autocrlf', 'false');
    git(dir, 'remote', 'add', 'origin', origin);
    git(dir, 'fetch', '--quiet', '--tags', 'origin');
    git(dir, 'checkout', '--quiet', '--force', `v${version}`);
    git(dir, 'branch', '--quiet', '--track', 'master', 'origin/master');

    instance.publish([...newer].reverse());
    const container = { ...instance.state.containers.veyvox, image: `sha256:${version}` };
    instance.change({ images, registry, tags: { [imageOf(version)]: `sha256:${version}` }, containers: { veyvox: container } });
    return instance;
  }

  /** Gets the files of this version under a tag, as for a pre-release. */
  checkOutAs(tag) {
    git(this.dir, 'fetch', '--quiet', 'origin');
    git(this.dir, 'tag', tag, 'origin/master');
    git(this.dir, 'checkout', '--quiet', tag);
  }

  get state() {
    return JSON.parse(fs.readFileSync(this.stateFile, 'utf8'));
  }

  set state(state) {
    fs.writeFileSync(this.stateFile, JSON.stringify(state));
  }

  change(changes) {
    this.state = { ...this.state, ...changes };
  }

  program(name, text) {
    fs.writeFileSync(path.join(this.base, 'bin', name), text, { mode: 0o755 });
  }

  write(name, text) {
    fs.mkdirSync(path.dirname(path.join(this.dir, name)), { recursive: true });
    fs.writeFileSync(path.join(this.dir, name), text);
  }

  read(name) {
    return fs.readFileSync(path.join(this.dir, name), 'utf8');
  }

  has(name) {
    return fs.existsSync(path.join(this.dir, name));
  }

  backups() {
    return this.has('data/backups') ? fs.readdirSync(path.join(this.dir, 'data/backups')).sort() : [];
  }

  /** Runs one of the scripts to its end. */
  async run(script, args = [], { input = '', env = {} } = {}) {
    const child = spawn('bash', [`./${script}`, ...args], {
      cwd: this.dir, timeout: 300_000,
      env: {
        ...process.env,
        FAKE_STATE: this.stateFile,
        FAKE_LATEST: path.join(this.base, 'latest.json'),
        FAKE_RELEASES: path.join(this.base, 'releases.json'),
        FAKE_DOCKER: path.join(FIXTURES, 'docker.mjs'),
        PATH: `${path.join(this.base, 'bin')}${path.delimiter}${process.env.PATH}`,
        POLL_SECONDS: '0',
        // Never the systemd of the machine that runs the tests.
        SYSTEMD_RUNNING: path.join(this.base, 'systemd'),
        SYSTEMD_UNITS: path.join(this.base, 'units'),
        ...env,
      },
    });
    let output = '';
    for (const stream of [child.stdout, child.stderr]) {
      stream.setEncoding('utf8').on('data', (text) => {
        output += text;
      });
    }
    // A script that never asks may be gone before it is given its answers.
    child.stdin.on('error', () => {});
    child.stdin.end(input);
    const [status] = await once(child, 'close');
    return { status, output };
  }

  remove() {
    fs.rmSync(this.base, { recursive: true, force: true, maxRetries: 5 });
  }
}

/** What Compose starts for a version. A release is `latest`. */
function imageOf(version) {
  return version.includes('-') ? IMAGE.replace('latest', version) : IMAGE;
}

function git(cwd, ...args) {
  const result = spawnSync('git', ['-c', 'user.name=test', '-c', 'user.email=test@example.com', '-c', 'core.autocrlf=false', ...args], { cwd, encoding: 'utf8' });
  if (result.status !== 0) {
    throw new Error(`git ${args.join(' ')}: ${result.stderr}`);
  }
}

function commit(cwd, message) {
  git(cwd, 'add', '--all');
  git(cwd, 'commit', '--quiet', '--no-gpg-sign', '--message', message);
}

function copyFiles(to) {
  for (const name of FILES) {
    const target = path.join(to, name);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, fs.readFileSync(path.join(ROOT, name), 'utf8').replaceAll('\r\n', '\n'));
    fs.chmodSync(target, 0o755);
  }
}
