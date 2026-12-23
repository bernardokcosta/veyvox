// k6 scenarios for a server started on a directory made by seed.mjs. See
// README.md. k6 is an external program (AGPL): it is never a dependency of
// this repository and never a CI step.
//
//   k6 run -e SEED=<dir>/seed.json -e SCENARIO=steady|ramp|reconnect scripts/load/ws.k6.js
import http from 'k6/http';
import { check } from 'k6';
import { SharedArray } from 'k6/data';
import { WebSocket } from 'k6/websockets';
import { Counter, Rate, Trend } from 'k6/metrics';

const ORIGIN = __ENV.ORIGIN || 'http://127.0.0.1:3999';
const SCENARIO = __ENV.SCENARIO || 'steady';
const CLIENTS = Number(__ENV.CLIENTS || 50);
const DURATION = Number(__ENV.DURATION || 60); // seconds
const SEND_EVERY = Number(__ENV.SEND_EVERY || 5); // seconds between one client's messages
const HISTORY_EVERY = Number(__ENV.HISTORY_EVERY || 15);
const RECONNECT_ROUNDS = Number(__ENV.ROUNDS || 5);
const ROUND_SECONDS = 15;

if (!__ENV.SEED) throw new Error('Pass the file seed.mjs wrote: -e SEED=<dir>/seed.json');
if (/^https?:\/\/(127\.0\.0\.1|localhost|\[::1\])(:\d+)?$/.test(ORIGIN) === false && __ENV.ALLOW_REMOTE !== '1') {
  throw new Error('ORIGIN is another machine. Add -e ALLOW_REMOTE=1 if it is a disposable server of yours.');
}

const users = new SharedArray('users', () => JSON.parse(open(__ENV.SEED)).users);
const channelIds = new SharedArray('channels', () => JSON.parse(open(__ENV.SEED)).channelIds);
if (CLIENTS > users.length) throw new Error(`CLIENTS=${CLIENTS} needs a seed with at least that many --users`);

const readyTime = new Trend('veyvox_ws_ready_ms', true); // connect + auth + `ready` payload
const deliveryTime = new Trend('veyvox_message_delivery_ms', true); // send to the sender's own echo
const historyTime = new Trend('veyvox_history_ms', true);
const sent = new Counter('veyvox_messages_sent');
const received = new Counter('veyvox_messages_received');
const failures = new Rate('veyvox_failures'); // sockets, messages and requests that did not complete

const scenarios = {
  // Everybody online and chatting.
  steady: { executor: 'per-vu-iterations', vus: CLIENTS, iterations: 1, maxDuration: `${DURATION + 60}s` },
  // More and more clients, to find where latency or errors start to climb.
  ramp: {
    executor: 'ramping-vus', startVUs: 1, gracefulStop: '30s', gracefulRampDown: '30s',
    stages: [{ duration: `${DURATION}s`, target: CLIENTS }, { duration: '30s', target: CLIENTS }],
  },
  // Everybody comes back in the same second, as after a server restart.
  reconnect: { executor: 'per-vu-iterations', vus: CLIENTS, iterations: RECONNECT_ROUNDS, maxDuration: `${(RECONNECT_ROUNDS + 2) * ROUND_SECONDS}s` },
};
if (!scenarios[SCENARIO]) throw new Error(`Unknown SCENARIO "${SCENARIO}"`);

export const options = {
  scenarios: { [SCENARIO]: scenarios[SCENARIO] },
  summaryTrendStats: ['med', 'p(95)', 'p(99)', 'max'],
  // Only correctness has a threshold: latency depends on the machine, which is what is being measured.
  thresholds: { veyvox_failures: ['rate<0.01'], checks: ['rate>0.99'] },
};

/**
 * One client session: connect, authenticate, then chat (or only stay, with
 * `chat: false`) for `seconds`. k6 ends the iteration once the socket is
 * closed and no timer is left.
 */
function session(seconds, chat) {
  const user = users[(__VU - 1) % users.length];
  const channelId = channelIds[(__VU - 1) % channelIds.length];
  const pending = {};
  const timers = [];
  let nextMessage = 0;
  let isReady = false;
  const startedAt = Date.now();
  const socket = new WebSocket(`${ORIGIN.replace(/^http/, 'ws')}/ws`);

  const finish = () => {
    timers.splice(0).forEach(clearInterval);
    clearTimeout(end);
    for (const nonce of Object.keys(pending)) {
      failures.add(1); // never came back
      delete pending[nonce];
    }
  };
  const end = setTimeout(() => {
    timers.splice(0).forEach(clearInterval);
    // Give the last messages a moment to return before counting them as lost.
    setTimeout(() => socket.close(), 2000);
  }, seconds * 1000);

  const send = () => {
    const nonce = `load-${__VU}-${__ITER}-${nextMessage++}`;
    pending[nonce] = Date.now();
    sent.add(1);
    socket.send(JSON.stringify({ type: 'message_create', channelId, content: `${nonce} lorem ipsum dolor sit amet` }));
  };
  const readHistory = () => {
    const response = http.get(`${ORIGIN}/api/channels/${channelId}/messages?limit=50`, {
      headers: { Authorization: `Bearer ${user.token}` }, tags: { name: 'history' },
    });
    historyTime.add(response.timings.duration);
    failures.add(!check(response, { 'history is 200': r => r.status === 200 }));
  };

  socket.addEventListener('open', () => socket.send(JSON.stringify({ type: 'auth', token: user.token })));
  socket.addEventListener('message', ({ data }) => {
    const event = JSON.parse(data);
    if (event.type === 'ready') {
      isReady = true;
      readyTime.add(Date.now() - startedAt);
      if (!chat) return;
      readHistory();
      // Spread the first messages: real people do not press Enter together.
      timers.push(setInterval(send, SEND_EVERY * 1000 * (0.75 + Math.random() / 2)));
      timers.push(setInterval(readHistory, HISTORY_EVERY * 1000));
    } else if (event.type === 'message_created') {
      received.add(1);
      const nonce = event.message.content.split(' ', 1)[0];
      if (pending[nonce] === undefined) return;
      deliveryTime.add(Date.now() - pending[nonce]);
      delete pending[nonce];
      failures.add(0);
    } else if (event.type === 'error') {
      failures.add(1);
      console.error(`server error: ${event.message}`);
    }
  });
  socket.addEventListener('error', event => console.error(`socket error: ${event.error}`));
  socket.addEventListener('close', () => {
    failures.add(!check(isReady, { 'session became ready': value => value }));
    finish();
  });
}

export default function () {
  if (SCENARIO === 'reconnect') {
    // Line every client up on the same wall-clock second.
    const round = ROUND_SECONDS * 1000;
    setTimeout(() => session(ROUND_SECONDS - 8, false), round - (Date.now() % round));
    return;
  }
  session(SCENARIO === 'ramp' ? 30 : DURATION, true);
}
