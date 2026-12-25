// A whole call with a real-time game in it, on this computer: a disposable
// server, a real LiveKit, one browser per person and the probe game. Prints
// what Veyvox costs the game. See README.md.
//
//   node scripts/load/game-call.mjs --livekit <livekit-server> --browser <chrome|msedge|electron> [options]
import { spawn, spawnSync } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { gzipSync } from 'node:zlib';
import { launch, sleep, until } from './cdp.mjs';

const { values: options } = parseArgs({
  options: {
    livekit: { type: 'string' },
    browser: { type: 'string' },
    /** Browser of the other people; the measured one's by default. */
    'peer-browser': { type: 'string' },
    people: { type: 'string', default: '6' },
    cameras: { type: 'string', default: '2' },
    seconds: { type: 'string', default: '30' },
    /** Slows the measured page's processor down this many times. */
    slow: { type: 'string', default: '1' },
    /** Milliseconds of work the game does per frame. 0 leaves only Veyvox's part in the times. */
    'frame-work': { type: 'string', default: '8' },
    /** Count the frames of Veyvox's page, which makes it draw all of them. */
    frames: { type: 'boolean', default: false },
    mobile: { type: 'boolean', default: false },
    'no-share': { type: 'boolean', default: false },
    /** A module whose default export runs in the measured call instead of the plain wait. */
    script: { type: 'string' },
    label: { type: 'string', default: '' },
    out: { type: 'string' },
  },
});
if (!options.livekit || !options.browser) throw new Error('--livekit and --browser are required');
const people = Math.min(6, Math.max(2, Number(options.people)));
const isElectron = /electron(\.exe)?$/i.test(options.browser);
const peerBrowser = options['peer-browser'] ?? options.browser;
const PORT = 3998;
const LIVEKIT_PORT = 7890;
const origin = `http://127.0.0.1:${PORT}`;
/** `onNewDocument`, if it exports one, runs in the measured page before Veyvox. */
const script = options.script && await import(pathToFileURL(path.resolve(options.script)).href);
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-game-call-'));
const cleanups = [() => fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 })];
const here = import.meta.dirname;
const serverDir = path.resolve(here, '../../packages/server');

function start(command, args, settings) {
  const child = spawn(command, args, { stdio: ['ignore', 'pipe', 'pipe'], ...settings });
  let output = '';
  for (const stream of [child.stdout, child.stderr]) stream.on('data', (data) => { output = (output + data).slice(-8000); });
  cleanups.push(() => { child.kill(); });
  return { child, output: () => output };
}

/** Seeding opens the database, so it runs in a process of its own that ends before the server starts. */
function seed() {
  const code = `
    import { openDisposable, seedDataset } from ${JSON.stringify(new URL('./disposable.mjs', import.meta.url).href)};
    const target = await openDisposable(${JSON.stringify(path.join(root, 'instance'))});
    const { userIds, spaceId } = seedDataset(target, { users: ${people}, channels: 1, messages: 200 });
    const channelId = target.snowflake.generateSnowflake();
    const { schema } = target.database;
    target.db.insert(schema.channels).values({ id: channelId, spaceId, name: 'Call', type: 'voice', position: 1, createdAt: Date.now() }).run();
    target.raw.prepare('UPDATE users SET is_admin = 1 WHERE id = ?').run(userIds[0]);
    const tokens = userIds.map((userId, index) => target.auth.signJwt({ userId, username: 'load_' + index }));
    target.database.closeDatabase();
    console.log('\\nSEED' + JSON.stringify({ env: target.env, spaceId, channelId, tokens }));`;
  const { stdout, stderr } = spawnSync(process.execPath, ['--input-type=module', '-e', code], { encoding: 'utf8' });
  const line = stdout.split('\n').find((text) => text.startsWith('SEED'));
  if (!line) throw new Error(`Seeding failed: ${stderr}`);
  return JSON.parse(line.slice(4));
}

function tar(files) {
  const chunks = [];
  for (const [name, content] of files) {
    const header = Buffer.alloc(512);
    const octal = (value, at, length) => header.write(`${value.toString(8).padStart(length - 1, '0')}\0`, at, length, 'ascii');
    header.write(name, 0, 100, 'utf8');
    octal(0o644, 100, 8); octal(0, 108, 8); octal(0, 116, 8); octal(content.length, 124, 12); octal(0, 136, 12);
    header.fill(' ', 148, 156);
    header.write('0', 156); header.write('ustar\0' + '00', 257, 'ascii');
    octal(header.reduce((sum, byte) => sum + byte, 0), 148, 8);
    chunks.push(header, content, Buffer.alloc((512 - (content.length % 512)) % 512));
  }
  return gzipSync(Buffer.concat([...chunks, Buffer.alloc(1024)]));
}

/** Serves the probe game the way a release page would. */
async function servePlugin() {
  const dir = path.join(here, 'game-probe');
  const svg = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"/>');
  const bundle = tar([
    ['server.mjs', fs.readFileSync(path.join(dir, 'server.mjs'))],
    ...fs.readdirSync(path.join(dir, 'web')).map((name) => [`web/${name}`, fs.readFileSync(path.join(dir, 'web', name))]),
    ['web/icon.svg', svg], ['web/cover.svg', svg],
  ]);
  const server = http.createServer((request, response) => {
    const { port } = server.address();
    response.end(request.url === '/bundle.tar.gz' ? bundle : JSON.stringify({
      schemaVersion: 1, id: 'game-probe', name: 'Probe', version: '1.0.0', description: 'Measures the call', author: 'Veyvox',
      license: 'AGPL-3.0-only', minPlayers: 1, maxPlayers: 6, capabilities: {}, permissions: ['realtime.data'],
      bundle: { url: `http://127.0.0.1:${port}/bundle.tar.gz`, sha256: createHash('sha256').update(bundle).digest('hex'), sizeBytes: bundle.length },
      entry: { server: 'server.mjs', client: 'web/index.html', icon: 'web/icon.svg', cover: 'web/cover.svg' },
    }));
  });
  await new Promise((resolve) => { server.listen(0, '127.0.0.1', resolve); });
  cleanups.push(() => { server.close(); });
  return `http://127.0.0.1:${server.address().port}/manifest.json`;
}

/** Speech-like noise: bursts of 0.3 to 1.5 s with short pauses, different for everyone. */
function speech(file, seedNumber) {
  const rate = 48_000;
  const pcm = Buffer.alloc(44 + rate * 2 * 20);
  pcm.write('RIFF', 0); pcm.writeUInt32LE(pcm.length - 8, 4); pcm.write('WAVEfmt ', 8); pcm.writeUInt32LE(16, 16);
  pcm.writeUInt16LE(1, 20); pcm.writeUInt16LE(1, 22); pcm.writeUInt32LE(rate, 24); pcm.writeUInt32LE(rate * 2, 28);
  pcm.writeUInt16LE(2, 32); pcm.writeUInt16LE(16, 34); pcm.write('data', 36); pcm.writeUInt32LE(pcm.length - 44, 40);
  let state = seedNumber * 7919 + 1;
  const random = () => { state = (Math.imul(state, 1664525) + 1013904223) >>> 0; return state / 2 ** 32; };
  let left = 0;
  let talking = false;
  let pitch = 140;
  for (let n = 0; n < rate * 20; n++) {
    if (left-- <= 0) {
      talking = !talking;
      left = rate * (talking ? 0.3 + random() * 1.2 : 0.3 + random() * 0.9);
      pitch = 110 + random() * 120;
    }
    const time = n / rate;
    let value = 0;
    if (talking) for (let harmonic = 1; harmonic < 9; harmonic++) value += Math.sin(2 * Math.PI * pitch * harmonic * time) / harmonic;
    pcm.writeInt16LE(Math.round(value * (0.6 + 0.4 * Math.sin(2 * Math.PI * 4 * time)) * 6000), 44 + n * 2);
  }
  fs.writeFileSync(file, pcm);
}

/** A camera made in the page: Edge's own fake one ends the moment it is opened without a window. */
const CAMERA = `{
  const open = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
  navigator.mediaDevices.getUserMedia = async (constraints) => {
    if (!constraints.video) return open(constraints);
    const canvas = Object.assign(document.createElement('canvas'), { width: 1280, height: 720 });
    const context = canvas.getContext('2d');
    let frame = 0;
    setInterval(() => {
      context.fillStyle = \`hsl(\${frame % 360} 40% 40%)\`; context.fillRect(0, 0, 1280, 720);
      context.fillStyle = '#fff'; context.fillRect((frame++ * 9) % 1200, 300, 80, 120);
    }, 33);
    return canvas.captureStream(30);
  };
}`;

async function openPerson(index, seeded) {
  const measured = index === 0;
  const wav = path.join(root, `voice-${index}.wav`);
  speech(wav, index + 1);
  const electron = measured && isElectron;
  const executable = measured ? options.browser : peerBrowser;
  const browser = await launch({
    executable, profile: path.join(root, `profile-${index}`),
    prefix: electron ? [path.join(here, 'game-call-electron.cjs')] : ['--headless=new'],
    args: [`--use-file-for-fake-audio-capture=${wav}`, `--window-size=${measured ? '1600,900' : '900,600'}`],
  });
  cleanups.push(() => browser.close());
  const page = electron ? await browser.firstPage() : await browser.newPage();
  page.browser = browser;
  await page.send('Page.addScriptToEvaluateOnNewDocument', { source: `try {
    localStorage.setItem('backspace_token', ${JSON.stringify(seeded.tokens[index])});
    localStorage.setItem('backspace-language', 'en');
    ${measured ? '' : CAMERA}
    window.probeConnections = [];
    window.RTCPeerConnection = class extends RTCPeerConnection { constructor(...args) { super(...args); probeConnections.push(this); } };
    ${measured ? script?.onNewDocument ?? '' : ''}
    localStorage.setItem('veyvox-game-perf', '${measured && options.frames ? 'frames' : '1'}');
  } catch {}` });
  if (measured && options.mobile) {
    await page.send('Emulation.setDeviceMetricsOverride', { width: 412, height: 900, deviceScaleFactor: 2, mobile: true });
    await page.send('Emulation.setTouchEmulationEnabled', { enabled: true });
  }
  await page.send('Page.navigate', { url: `${origin}/channels/${seeded.spaceId}${measured && options.mobile ? '' : `/${seeded.channelId}`}` });
  if (measured && options.mobile) {
    await page.click('Call', 30_000);
    await page.click('Join');
  } else await page.click('Join Voice', 30_000);
  await until(`load_${index} in the call`, () => page.evaluate(`[...document.querySelectorAll('button')].some((button) => button.getAttribute('aria-label') === 'Games' && !button.disabled)`));
  return page;
}

function metricsOf({ metrics }) {
  return Object.fromEntries(metrics.map(({ name, value }) => [name, value]));
}

async function measure(page, call) {
  const wait = Number(options.seconds) * 1000;
  const cpu = async () => (await page.connection.send('SystemInfo.getProcessInfo').catch(() => ({ processInfo: [] }))).processInfo;
  const [before, cpuBefore] = [metricsOf(await page.send('Performance.getMetrics')), await cpu()];
  await page.evaluate('veyvoxGamePerf.reset()');
  await page.evaluateInGame('probeReset()');
  const extra = script
    ? await script.default(page, { sleep, until, wait, ...call })
    : await sleep(wait);
  const [host, game] = [await page.evaluate('veyvoxGamePerf.report()'), await page.evaluateInGame('probeReport()')];
  const [after, cpuAfter] = [metricsOf(await page.send('Performance.getMetrics')), await cpu()];
  const share = (name) => Math.round(((after[name] - before[name]) / (after.Timestamp - before.Timestamp)) * 1000) / 10;
  const processSeconds = {};
  for (const { id, type, cpuTime } of cpuAfter) {
    const earlier = cpuBefore.find((process) => process.id === id);
    if (earlier) processSeconds[type] = Math.round(((processSeconds[type] ?? 0) + (cpuTime - earlier.cpuTime) / (after.Timestamp - before.Timestamp) * 100) * 10) / 10;
  }
  delete host.game;
  return {
    gameHasItsOwnProcess: page.isolatedFrames.size > 0,
    /** Percent of the time the page's main thread was busy. */
    mainThread: { all: share('TaskDuration'), script: share('ScriptDuration'), style: share('RecalcStyleDuration'), layout: share('LayoutDuration') },
    processorPercent: processSeconds, host, game, script: extra, pageErrors: page.errors.slice(0, 5),
  };
}

async function main() {
  const seeded = seed();
  const secret = randomBytes(24).toString('hex');
  const livekitConfig = path.join(root, 'livekit.json');
  fs.writeFileSync(livekitConfig, JSON.stringify({
    port: LIVEKIT_PORT, bind_addresses: ['127.0.0.1'], keys: { probe: secret },
    rtc: { tcp_port: LIVEKIT_PORT + 1, udp_port: LIVEKIT_PORT + 2, use_external_ip: false, node_ip: '127.0.0.1', enable_loopback_candidate: true },
    logging: { level: 'warn' },
  }));
  const livekit = start(options.livekit, ['--config', livekitConfig], {});
  const server = start(process.execPath, ['--import', 'tsx/esm', 'src/index.ts'], {
    cwd: serverDir,
    env: {
      ...process.env, ...seeded.env, HOST: '127.0.0.1', PORT: String(PORT), DISABLE_RATE_LIMITS: '1', BACKUP_DISABLED: '1',
      LIVEKIT_URL: `ws://127.0.0.1:${LIVEKIT_PORT}`, LIVEKIT_API_KEY: 'probe', LIVEKIT_API_SECRET: secret,
    },
  });
  await Promise.all([
    until('LiveKit', async () => (await fetch(`http://127.0.0.1:${LIVEKIT_PORT}`)).ok, 15_000)
      .catch((error) => { throw new Error(`${error.message}\n${livekit.output()}`); }),
    until('the server', async () => (await fetch(`${origin}/api/health`)).ok, 40_000)
      .catch((error) => { throw new Error(`${error.message}\n${server.output()}`); }),
  ]);
  const manifestUrl = await servePlugin();
  const installed = await fetch(`${origin}/api/admin/games`, {
    method: 'POST', headers: { Authorization: `Bearer ${seeded.tokens[0]}`, 'Content-Type': 'application/json' }, body: JSON.stringify({ manifestUrl }),
  });
  if (!installed.ok) throw new Error(`Installing the probe failed: ${await installed.text()}`);

  const pages = await Promise.all(Array.from({ length: people }, (_, index) => openPerson(index, seeded)));
  const [measuredPage, ...others] = pages;
  const shot = (page, name) => (options.out ? page.screenshot(path.join(path.resolve(options.out), `${options.label || 'run'}-${name}.png`)).catch(() => {}) : undefined);
  try {
    if (!options['no-share']) {
      await others[0].click('Share Screen');
      await others[0].click('Choose');
      await others[0].click('Start stream');
    }
    await Promise.all((Number(options.cameras) > 0 ? others.slice(-Number(options.cameras)) : []).map(async (page) => {
      await page.click('Turn On Camera');
      await until('the camera', () => page.evaluate(`[...document.querySelectorAll('button')].some((button) => (button.getAttribute('aria-label') ?? button.title) === 'Turn Off Camera')`))
        .catch(async (error) => { throw new Error(`${error.message}: ${await page.evaluate("document.body.innerText.slice(-200)")} ${page.errors.join()}`); });
    }));
    if (!options['no-share']) await measuredPage.click('Watch Stream');
    await measuredPage.click('Games');
    await measuredPage.click('1–6 players');
    await until('the probe game', () => measuredPage.evaluateInGame('typeof probeReport === "function"'));
    await Promise.all(others.map((page) => page.click('Join game room')));
    await until('every player', async () => (await measuredPage.evaluateInGame('probeReport()')).peers === people - 1, 20_000);
    const slow = Number(options.slow);
    if (slow > 1) await measuredPage.send('Emulation.setCPUThrottlingRate', { rate: slow });
    await measuredPage.evaluateInGame(`window.probeFrameWork = ${Number(options['frame-work'])}`);
    await sleep(3000);
  } catch (error) {
    await shot(measuredPage, 'failed');
    await shot(others[0], 'failed-other');
    throw error;
  }
  const result = { label: options.label, people, cameras: Number(options.cameras), share: !options['no-share'], mobile: options.mobile, slow: Number(options.slow), frameWork: Number(options['frame-work']), ...await measure(measuredPage, { others, origin, tokens: seeded.tokens }) };
  await shot(measuredPage, 'game');
  const text = JSON.stringify(result, null, 2);
  if (options.out) fs.writeFileSync(path.join(path.resolve(options.out), `${options.label || 'run'}.json`), text);
  console.log(text);
}

try {
  await main();
} catch (error) {
  console.error(error);
  process.exitCode = 1;
} finally {
  for (const cleanup of cleanups.reverse()) await Promise.resolve(cleanup()).catch?.(() => {});
}
process.exit();
