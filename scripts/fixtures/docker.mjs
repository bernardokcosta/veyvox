// Plays Docker for the tests of install.sh, update.sh, backup.sh and restore.sh. It
// keeps its containers and images in the JSON file that FAKE_STATE names, and does what
// the two servers do with the files of the instance:
//
//   1.x      writes data/backspace.db while it runs
//   veyvox   makes data/veyvox.db from it at the first start, and waits while 1.x runs
//
// A database is a text file here: whose it is on the first line, then its messages.
// Whatever a script asks for that this does not know ends in an error.

import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const POWER_OUT = 99;
const [LEGACY, CURRENT, DAMAGED] = ['legacy', 'current', 'damaged'];

const stateFile = process.env.FAKE_STATE;
const state = JSON.parse(fs.readFileSync(stateFile, 'utf8'));
const args = process.argv.slice(2);

function finish(code = 0) {
  fs.writeFileSync(stateFile, JSON.stringify(state, null, 2));
  process.exit(code);
}

function say(text) {
  process.stdout.write(`${text}\n`);
}

function fail(text) {
  process.stderr.write(`${text}\n`);
  finish(1);
}

/** Notes something that changes the machine. The test can make it fail or be the last. */
function changing(what, change) {
  state.changes.push(what);
  if (state.failing.some((name) => what.startsWith(name))) {
    fail(`fake docker: ${what} fails`);
  }

  const result = change();
  if (state.changes.length === state.powerOutAfter) {
    finish(POWER_OUT);
  }
  return result;
}

const container = (name) => state.containers[name];

/** What Compose reads: the files, with the settings of .env in them. */
function project() {
  const settings = {};
  for (const line of fs.existsSync('.env') ? fs.readFileSync('.env', 'utf8').split('\n') : []) {
    const at = line.indexOf('=');
    if (at > 0 && !line.startsWith('#')) {
      settings[line.slice(0, at)] = line.slice(at + 1);
    }
  }

  const services = {};
  for (const file of (settings.COMPOSE_FILE ?? 'docker-compose.yml').split(':')) {
    const section = fs.readFileSync(file, 'utf8').split(/^services:$/m)[1].split(/^\w+:$/m)[0];
    for (const [, name, body] of section.matchAll(/^ {2}([\w-]+):\n((?: {4}.*\n|\s*\n| *#.*\n)*)/gm)) {
      const image = /^ {4}image: (.*)$/m.exec(body)?.[1];
      services[name] ??= image?.replace(/\$\{(\w+):-([^}]*)\}/g, (_, key, usual) => settings[key] || usual);
    }
  }
  return services;
}

/** The contents of a database, and changes to them, by the server that has it open. */
const database = {
  file: (name) => path.join('data', name),
  exists: (name) => fs.existsSync(path.join('data', name)),
  read: (name) => fs.readFileSync(path.join('data', name), 'utf8').split('\n').filter(Boolean),
  write: (name, lines) => fs.writeFileSync(path.join('data', name), `${lines.join('\n')}\n`),
};

/** Starts a container and lets its server do what it does first. */
function start(name) {
  const it = container(name);
  const image = state.images[it.image] ?? {};
  it.state = 'running';
  it.health = 'healthy';
  it.restarts = 0;

  if (image.program === CURRENT) {
    const waiting = container('backspace')?.state === 'running';
    if (!waiting && !database.exists('veyvox.db') && database.exists('backspace.db')) {
      database.write('veyvox.db', [CURRENT, ...database.read('backspace.db').slice(1)]);
    }
    if (waiting || image.broken) {
      it.health = 'starting';
      it.state = 'restarting';
    }
  }
}

/** Compose's `up` for one service. */
function up(service) {
  const reference = project()[service];
  if (!reference) {
    fail(`no such service: ${service}`);
  }
  if (!state.tags[reference]) {
    pull(reference);
  }

  const image = state.tags[reference];
  if (container(service)?.image !== image) {
    state.containers[service] = { image, project: 'instance', data: path.resolve('data') };
    start(service);
  } else if (container(service).state !== 'running') {
    start(service);
  }
}

function pull(reference) {
  if (!state.registry[reference]) {
    fail(`manifest unknown: ${reference}`);
  }
  state.tags[reference] = state.registry[reference];
}

/** `veyvox check` on a file in the data directory. */
function check(file) {
  const name = file.split('/data/')[1];
  const [kind] = database.read(name);
  if (kind !== CURRENT && kind !== LEGACY) {
    fail(`error: ${name} is ${kind ?? DAMAGED}`);
  }
  say(kind);
}

/** `docker run`: a program of the image, or shell code on the data directory. */
function run(rest) {
  const mounts = rest.flatMap((value, index) => (value === '-v' ? [rest[index + 1]] : []));
  const at = rest.findIndex((value) => state.tags[value] ?? state.registry[value]);
  if (at < 0) {
    fail(`fake docker: no image in ${rest.join(' ')}`);
  }
  const reference = rest[at];
  if (!state.tags[reference]) {
    pull(reference);
  }
  const command = rest.slice(at + 1);

  if (command[0] === 'veyvox' && command[1] === 'check') {
    if (state.images[state.tags[reference]].program !== CURRENT) {
      fail('exec: "veyvox": executable file not found in $PATH');
    }
    check(command[2]);
    return;
  }

  // Where the directory is in the container, for the code that runs here instead.
  let code = command[1];
  for (const mount of mounts) {
    const [from, to] = mount.split(':');
    const here = from.startsWith('/') ? from : path.join(state.volumes, from).replaceAll('\\', '/');
    code = code.replaceAll(to, here);
  }
  code = `veyvox() { node "$FAKE_DOCKER" fake-check "$2"; }\n${code}`;
  const result = spawnSync('bash', ['-c', code, ...command.slice(2)], { stdio: 'inherit' });
  if (result.status !== 0) {
    finish(result.status ?? 1);
  }
}

function inspect(field, name) {
  const it = container(name);
  if (!it) {
    fail(`Error: No such container: ${name}`);
  }
  const answers = [
    ['{{.State.Status}}, exit code', `${it.state}, exit code 1, started again ${it.restarts} times`],
    ['{{.State.Status}} (exit', `${it.state} (exit code 1)`],
    ['{{.State.Status}}', it.state],
    ['{{range .State.Health.Log', 'the health check said no'],
    ['{{if .State.Health}}{{range', 'the health check said no'],
    ['{{if .State.Health}}', it.health],
    ['{{range .Mounts}}', it.data],
    ['{{index .Config.Labels', it.project],
    ['{{.Config.Image}}', it.reference ?? 'ghcr.io/bernardokcosta/backspace:latest'],
    ['{{.Image}}', it.image],
    ['{{.RestartCount}}', it.state === 'restarting' ? (it.restarts += 1) : it.restarts],
  ];
  const answer = answers.find(([start]) => field.startsWith(start));
  if (!answer) {
    fail(`fake docker: unknown field ${field}`);
  }
  say(answer[1]);
}

function exec(rest) {
  const at = rest.findIndex((value) => container(value));
  const it = container(rest[at]);
  if (it?.state !== 'running') {
    fail('Error: container is not running');
  }
  const command = rest.slice(at + 1);
  const legacy = state.images[it.image].program === LEGACY;

  if (command[0] === 'node' && legacy) {
    if (command.at(-1) === 'src/scripts/snapshot.ts') {
      changing('backup of 1.x', () => {
        fs.mkdirSync('data/backups', { recursive: true });
        fs.copyFileSync(database.file('backspace.db'), 'data/backups/backspace-1-manual.db');
      });
    } else {
      say(state.images[it.image].version);
    }
  } else if (command[0] === 'veyvox' && !legacy && command[1] === 'version') {
    say(state.images[it.image].version);
  } else if (command[0] === 'veyvox' && !legacy && command[1] === 'backup') {
    changing('backup', () => {
      fs.mkdirSync('data/backups', { recursive: true });
      fs.copyFileSync(database.file('veyvox.db'), 'data/backups/veyvox-1-manual.db');
    });
  } else {
    fail(`exec: "${command[0]}": executable file not found in $PATH`);
  }
}

function compose(rest) {
  while (rest[0]?.startsWith('--project-name')) {
    rest = rest.slice(2);
  }
  const [verb, ...more] = rest;
  const service = more.filter((value) => !value.startsWith('-')).at(-1);

  switch (verb) {
    case 'version':
      return;
    case 'config':
      if (more[0] === '--services') {
        say(Object.keys(project()).join('\n'));
      } else if (more[0] === '--images') {
        say(project()[service]);
      }
      return;
    case 'pull':
    case 'build':
      if (!project()[service]) {
        fail(`no such service: ${service}`);
      }
      changing(`compose ${verb} ${service}`, () => pull(project()[service]));
      return;
    case 'stop':
      changing(`compose stop ${service}`, () => {
        container(service).state = 'exited';
      });
      return;
    case 'up':
      changing(`compose up ${service ?? 'all'}`, () => up(service ?? 'veyvox'));
      return;
    case 'logs':
      return;
    default:
      fail(`fake docker: compose ${rest.join(' ')}`);
  }
}

function docker([verb, ...rest]) {
  const name = rest.at(-1);
  switch (verb) {
    case 'info':
    case 'logs':
      return;
    case 'fake-check':
      return check(name);
    case 'compose':
      return compose(rest);
    case 'container':
      return inspect(rest[2], name);
    case 'inspect':
      return inspect(rest[1], name);
    case 'exec':
      return exec(rest);
    case 'run':
      return changing(`run ${rest.includes('check') ? 'check' : 'shell'}`, () => run(rest));
    case 'ps':
      return say(Object.keys(state.containers).filter((key) => container(key).state === 'running').join('\n'));
    case 'image':
      if (rest[0] === 'inspect') {
        return state.tags[name] ? say(state.tags[name]) : fail(`No such image: ${name}`);
      }
      return;
    case 'volume':
      return fs.existsSync(path.join(state.volumes, name)) ? undefined : fail('no such volume');
    case 'tag':
      return changing(`tag ${rest.join(' ')}`, () => {
        state.tags[name] = `sha256:${rest[0]}`;
      });
    case 'stop':
      return changing(`stop ${name}`, () => {
        container(name).state = 'exited';
      });
    case 'start':
      return changing(`start ${name}`, () => start(name));
    case 'rm':
      return changing(`rm ${name}`, () => {
        if (container(name)?.state === 'running' && !rest.includes('-f')) {
          fail(`cannot remove a running container: ${name}`);
        }
        delete state.containers[name];
      });
    default:
      return fail(`fake docker: ${[verb, ...rest].join(' ')}`);
  }
}

docker(args);
finish();
