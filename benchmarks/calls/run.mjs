// Calls of real browsers over a network that can be made worse, with failures if asked for.
import { performance } from 'node:perf_hooks';
import { sleep } from '../../crates/page/tests/browser/cdp.mjs';
import { copyData } from '../lib/data.mjs';
import { watchComputer } from '../lib/environment.mjs';
import { round, summary } from '../lib/numbers.mjs';
import { findMedia, readMediaProcesses, readProcess, used } from '../lib/processes.mjs';
import { besideMedia, helperProgram, startAndWait, stop } from '../lib/programs.mjs';
import { HERE, startServer } from '../lib/server.mjs';
import { openBrowser, openPerson } from './people.mjs';
import { describeQuality } from './quality.mjs';
import { CONNECTIONS, HEARD, describeFailure } from './recovery.mjs';

/** Where `veyvox-media` listens. Browsers reach it through the simulated network at `HERE`. */
const MEDIA_HOST = process.env.BENCH_MEDIA_HOST ?? '127.0.0.2';
const SECOND = 1000;
/** A recovery that takes longer than this has failed. */
const GIVE_UP_MS = 60_000;
/** What is heard for some time after it came back stays. */
const SETTLED_MS = 3_000;

const portsOf = ({ workers, port }) => Array.from({ length: workers }, (_, index) => port + index);

/** Opens everything for a case, gives it to `measure`, and closes it again whatever happens. */
async function withCalls(data, setup, measure) {
  const copy = copyData(data);
  const opened = [copy.remove];
  try {
    const ports = portsOf(setup);
    const network = await startAndWait(helperProgram(), ['network', MEDIA_HOST, setup.port, setup.workers,
      setup.delay, setup.jitter, setup.loss, setup.kbps]);
    opened.push(() => stop(network));
    const server = await startServer({
      directory: copy.directory,
      secret: data.secret,
      media: {
        MEDIA_WORKERS: String(setup.workers), MEDIA_PORT: String(setup.port), MEDIA_PUBLIC_HOST: HERE,
        // Inside WSL it listens on every address: the one it is reached at is not its own to know.
        ...(process.env.BENCH_MEDIA_SHELL ? {} : { MEDIA_LISTEN: MEDIA_HOST }),
      },
    });
    opened.push(server.stop);
    const browser = await openBrowser(copy.directory);
    opened.push(browser.close);
    const rooms = await fillRooms(browser, server.origin, data, setup);
    return await measure({ server, browser, rooms, ports });
  } finally {
    for (const close of opened.reverse()) await close();
  }
}

async function fillRooms(browser, origin, data, setup) {
  if (setup.rooms * setup.people > data.people.length) throw new Error(`Prepare ${setup.rooms * setup.people} people or more`);
  if (setup.rooms > data.voiceChannelIds.length) throw new Error(`There are ${data.voiceChannelIds.length} voice channels`);
  const rooms = [];
  for (let room = 0; room < setup.rooms; room += 1) {
    const people = [];
    for (let place = 0; place < setup.people; place += 1) {
      const index = room * setup.people + place;
      people.push(await openPerson(browser, {
        origin, token: data.people[index].token, spaceId: data.spaceId, channelId: data.voiceChannelIds[room], index: place,
      }));
    }
    rooms.push(people);
    await startCall(people, room, setup);
  }
  return rooms;
}

async function startCall(people, room, setup) {
  for (const person of people) await person.join(`voice-${room}`);
  await Promise.all(people.map((person) => person.hearsAll(people.length - 1)));
  if (setup.sends.includes('camera')) await Promise.all(people.map((person) => person.startCamera()));
  if (setup.sends.includes('screen')) {
    await people[0].shareScreen();
    await Promise.all(people.slice(1).map((person) => person.watchShare()));
  }
}

/**
 * After a failure all calls are where there was still a worker. Every other one is started
 * again, which puts it on the worker that has the fewest: so each failure finds calls that it
 * is about and calls that it is not about.
 */
async function spreadCalls(rooms, setup) {
  for (const [room, people] of rooms.entries()) {
    if (room % 2 === 0) continue;
    for (const person of people) await person.leave();
    await startCall(people, room, setup);
  }
}

/** How good the calls are, and what they cost, for as long as `setup.seconds`. */
export function measureQuality(data, setup) {
  return withCalls(data, setup, async ({ server, browser, rooms, ports }) => {
    await sleep(setup.warmup * SECOND);
    const people = rooms.flat();
    const pids = await findMedia(ports);
    const readAll = async () => ({
      at: performance.now(),
      people: await Promise.all(people.map((person) => person.read())),
      server: await readProcess(server.pid),
      media: await readMediaProcesses(pids.values()),
    });
    const howBusy = watchComputer();
    const before = await readAll();
    await sleep(setup.seconds * SECOND);
    const after = await readAll();
    const seconds = (after.at - before.at) / SECOND;
    if (browser.connection.socket.readyState !== WebSocket.OPEN) throw new Error('The browser went away');
    return {
      seconds: round(seconds, 1),
      computerBusyPercent: howBusy(),
      quality: describeQuality(people.map((_, index) => ({ before: before.people[index], after: after.people[index] }))),
      server: used(before.server, after.server, seconds),
      media: Object.fromEntries([...pids].map(([port, pid]) => [port, used(before.media[pid], after.media[pid], seconds)])),
      callsOnPort: Object.fromEntries(ports.map((port) => [port, rooms.filter((_, room) => after.people[room * setup.people].ports.includes(port)).length])),
    };
  });
}

/** Ends the program of one worker again and again, and listens to what people hear of it. */
export function measureRecovery(data, setup) {
  return withCalls(data, setup, async ({ server, rooms, ports }) => {
    await sleep(setup.warmup * SECOND);
    const failures = [];
    for (let count = 0; count < setup.failures; count += 1) {
      failures.push(await failOnce(rooms, ports, ports[count % ports.length], setup.people - 1));
      if (count + 1 === setup.failures) break;
      if (setup.workers > 1) await spreadCalls(rooms, setup);
      await sleep(setup.pause * SECOND);
    }
    const timesOf = (name) => failures.map((failure) => failure[name]).filter((time) => time !== null);
    const sum = (name) => failures.reduce((total, failure) => total + failure[name], 0);
    const metrics = await server.metrics();
    return {
      failures: failures.length,
      failuresWithCalls: failures.filter(({ affectedRooms }) => affectedRooms > 0).length,
      recoveredMs: summary(timesOf('recoveredMs'), 0),
      picturesMs: setup.sends === 'voice' ? null : summary(timesOf('picturesMs'), 0),
      notRecovered: failures.filter(({ peopleNotRecovered }) => peopleNotRecovered > 0).length,
      peopleNotRecovered: sum('peopleNotRecovered'),
      healthyCut: sum('healthyCut'),
      healthyNegotiations: sum('healthyNegotiations'),
      each: failures,
      serverSaw: Object.fromEntries(Object.entries(metrics).filter(([name]) => /^veyvox_media_(worker|calls|recovery_seconds_(sum|count))/.test(name))),
    };
  });
}

async function failOnce(rooms, ports, port, others) {
  const where = await Promise.all(rooms.map(async ([person]) => (await person.read()).ports[0]));
  const pids = await findMedia(ports);
  const pid = pids.get(port);
  if (!pid) throw new Error(`Nothing listens on ${port}`);
  // Before the first version with a program for each worker, all ports go with one of them.
  const failedPorts = [...pids].filter(([, other]) => other === pid).map(([failed]) => failed);
  await Promise.all(rooms.flat().map((person) => person.takeTimeline()));
  await sleep(SECOND / 2);

  // Taken before the command, so that a time is never too short.
  const failedAt = Date.now();
  await besideMedia(`kill -ABRT ${pid}`);
  const people = rooms.map((room) => room.map(() => []));
  const affected = where.map((other) => failedPorts.includes(other));
  let settledSince = null;
  while (Date.now() - failedAt < GIVE_UP_MS) {
    await sleep(SECOND / 4);
    await Promise.all(rooms.flatMap((room, index) => room.map(async (person, place) => people[index][place].push(...await person.takeTimeline()))));
    const isBack = Date.now() - failedAt > SETTLED_MS && people.every((room, index) => !affected[index] || room.every((timeline) => timeline.at(-1)?.[HEARD] >= others && timeline.at(-1)[CONNECTIONS] > timeline[0][CONNECTIONS]));
    settledSince = isBack ? settledSince ?? Date.now() : null;
    if (settledSince && Date.now() - settledSince > SETTLED_MS) break;
  }
  return describeFailure(rooms.map((_, index) => ({ port: where[index], people: people[index] })), failedPorts, failedAt);
}
