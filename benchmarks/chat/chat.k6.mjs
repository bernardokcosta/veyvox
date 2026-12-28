// What people do in a chat, for k6 (https://k6.io). `bench.mjs chat` starts it: it needs a
// server that runs on synthetic data, and the file with the sessions of that data.
//
// Messages carry when they were sent. That is only right because all people are simulated
// on one computer, with one clock.
/* global __ENV, __VU, open, console, setTimeout, setInterval, clearInterval */
import http from 'k6/http';
import exec from 'k6/execution';
import { SharedArray } from 'k6/data';
import { Counter, Rate, Trend } from 'k6/metrics';
import { WebSocket } from 'k6/websockets';

const SECOND = 1000;
const setting = (name) => Number(__ENV[name]);
const { ORIGIN, SCENARIO, DATA, OUT } = __ENV;
const [CLIENTS, WARMUP, SECONDS] = ['CLIENTS', 'WARMUP', 'SECONDS'].map(setting);
const [EVERY, HISTORY, WAVES] = ['EVERY', 'HISTORY', 'WAVES'].map(setting);
/** People come over this long, or connecting would be what is measured. */
const ARRIVAL = Math.min(WARMUP / 2, 30);
/** What is on its way at the end gets this long to arrive. */
const REST = 3;
const WAVE_SECONDS = 10;
const LENGTH = WARMUP + (SCENARIO === 'reconnect' ? WAVES * WAVE_SECONDS : SECONDS);

const people = new SharedArray('people', () => JSON.parse(open(DATA)).people);
const channels = new SharedArray('channels', () => JSON.parse(open(DATA)).channelIds);

const ready = new Trend('ready_ms', true);
const acknowledged = new Trend('acknowledged_ms', true);
const delivered = new Trend('delivered_ms', true);
const history = new Trend('history_ms', true);
const back = new Trend('back_ms', true);
const synced = new Trend('synced_ms', true);
const sent = new Counter('sent');
const received = new Counter('received');
const bytes = new Counter('received_bytes');
const disconnected = new Counter('disconnected');
const missing = new Counter('missing');
const doubled = new Counter('doubled');
const failed = new Rate('failed');

export const options = {
  scenarios: {
    [SCENARIO]: { executor: 'per-vu-iterations', vus: CLIENTS, iterations: 1, maxDuration: `${LENGTH + 60}s` },
  },
  summaryTrendStats: ['count', 'med', 'p(95)', 'p(99)', 'max'],
  thresholds: { failed: ['rate<0.01'], missing: ['count==0'], doubled: ['count==0'] },
};

/** Where somebody writes: together, each in a channel, or in a small group. */
function channelOf(index) {
  if (SCENARIO === 'channel') return channels[0];
  if (SCENARIO === 'groups') return people[index].groupChannelId;
  return channels[index % channels.length];
}

/** Somebody at a client: connected, and back again when the connection breaks. */
class Person {
  constructor(index, begin) {
    this.token = people[index].token;
    this.index = index;
    this.channelId = channelOf(index);
    this.begin = begin;
    this.seen = 0;
    this.count = 0;
    this.sentIds = [];
    this.arrived = {};
  }

  isMeasured() {
    return Date.now() >= this.begin + WARMUP * SECOND;
  }

  connect(then) {
    const asked = Date.now();
    const socket = new WebSocket(`${ORIGIN.replace(/^http/, 'ws')}/ws`);
    this.socket = socket;
    socket.onopen = () => socket.send(JSON.stringify(this.session
      ? { type: 'resume', token: this.token, session: this.session, seen: this.seen }
      : { type: 'auth', token: this.token, resumable: true }));
    // One that was replaced may still say something. A client does not listen to it any more.
    const isOver = () => this.isDone || socket !== this.socket;
    socket.onmessage = ({ data }) => {
      if (isOver()) return;
      const event = JSON.parse(data);
      if (event.type === 'ready' || event.type === 'resumed') {
        if (event.type === 'ready') {
          this.session = event.session;
          this.seen = 0;
        }
        then(Date.now() - asked);
        return;
      }
      if (event.type === 'pong') return;
      this.seen += 1;
      if (this.isMeasured()) bytes.add(data.length);
      if (event.type === 'message_created') this.receive(event.message);
    };
    socket.onclose = () => {
      if (isOver()) return;
      disconnected.add(1);
      failed.add(1);
    };
  }

  receive({ id, content }) {
    const [mark, at, from] = content.split(' ');
    if (mark !== 'bench') return;
    if (this.isMeasured()) {
      received.add(1);
      if (Number(from) !== this.index) delivered.add(Date.now() - Number(at));
    }
    if (Number(from) === this.index) this.arrived[id] = (this.arrived[id] ?? 0) + 1;
  }

  async ask(method, path, body) {
    const answer = await http.asyncRequest(method, `${ORIGIN}/api${path}`, body && JSON.stringify(body), {
      headers: { Authorization: `Bearer ${this.token}`, 'Content-Type': 'application/json' }, tags: { name: method },
    });
    const isRight = answer.status >= 200 && answer.status < 300;
    failed.add(!isRight);
    if (!isRight) console.error(`${method} ${path.replace(/\d+/g, ':id')}: ${answer.status} ${answer.body}`);
    return { isRight, answer, milliseconds: answer.timings.duration };
  }

  async write() {
    const isMeasured = this.isMeasured();
    this.count += 1;
    const message = {
      content: `bench ${Date.now()} ${this.index} ${this.count} lorem ipsum dolor sit amet`,
      clientId: `bench-${this.index}-${this.count}-${this.begin}`,
    };
    const { isRight, answer, milliseconds } = await this.ask('POST', `/channels/${this.channelId}/messages`, message);
    if (!isRight) return;
    const { id } = answer.json();
    this.sentIds.push(id);
    if (isMeasured) {
      sent.add(1);
      acknowledged.add(milliseconds);
    }
    if (SCENARIO !== 'lost-answer') return;
    // As if the answer never came: the client says the same again and has to get the same.
    const again = await this.ask('POST', `/channels/${this.channelId}/messages`, message);
    if (again.isRight && again.answer.json().id !== id) doubled.add(1);
  }

  async readHistory() {
    const { isRight, milliseconds } = await this.ask('GET', `/channels/${this.channelId}/messages?limit=50`);
    if (isRight && this.isMeasured()) history.add(milliseconds);
  }

  /** Everything that was sent has to be there once, in the channel and in what came. */
  async check() {
    for (const id of this.sentIds) {
      const times = this.arrived[id] ?? 0;
      if (times === 0) missing.add(1);
      if (times > 1) doubled.add(1);
    }
    if (SCENARIO !== 'lost-answer' || this.sentIds.length === 0) return;
    const { isRight, answer } = await this.ask('GET', `/channels/${this.channelId}/messages?limit=100`);
    if (!isRight) return;
    const mine = answer.json().filter(({ content }) => content?.startsWith('bench ') && content.split(' ')[2] === String(this.index)).map(({ content }) => content);
    if (new Set(mine).size !== mine.length) doubled.add(1);
  }

  /** Loses the connection with everybody else, and does what a client does then. */
  breakOff() {
    this.socket.close();
    const cut = Date.now();
    this.connect(async (milliseconds) => {
      back.add(milliseconds);
      await this.readHistory();
      await this.write();
      synced.add(Date.now() - cut);
    });
  }
}

export default function live() {
  const person = new Person(__VU - 1, exec.scenario.startTime);
  const { begin } = person;
  const at = (seconds, act) => setTimeout(act, Math.max(0, begin + seconds * SECOND - Date.now()));
  const timers = [];
  const keepDoing = (act, seconds) => {
    // People do not press Enter together.
    setTimeout(() => {
      act();
      timers.push(setInterval(act, seconds * SECOND));
    }, Math.random() * seconds * SECOND);
  };

  at(ARRIVAL * person.index / CLIENTS, () => person.connect((milliseconds) => {
    ready.add(milliseconds);
    if (SCENARIO === 'idle' || SCENARIO === 'reconnect') return;
    keepDoing(() => person.write(), EVERY);
    keepDoing(() => person.readHistory(), HISTORY);
  }));
  if (SCENARIO === 'reconnect') {
    for (let wave = 0; wave < WAVES; wave += 1) at(WARMUP + wave * WAVE_SECONDS, () => person.breakOff());
  }
  at(LENGTH, () => timers.forEach(clearInterval));
  at(LENGTH + REST, async () => {
    await person.check();
    person.isDone = true;
    person.socket.close();
  });
}

export function handleSummary(data) {
  return { [OUT]: JSON.stringify(data) };
}
