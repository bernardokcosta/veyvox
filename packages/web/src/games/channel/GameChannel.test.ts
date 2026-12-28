import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { GameChannel, type GameChannelOptions } from './GameChannel';
import type { FromWorker, ToWorker } from './messages';

class FakeWorker {
  onmessage: ((event: { data: FromWorker }) => void) | null = null;
  told: ToWorker[] = [];
  postMessage(message: ToWorker) { this.told.push(message); }
  says(data: FromWorker) { this.onmessage?.({ data }); }
  /** The end of the connection the worker got. */
  get port() { return (this.told[0] as Extract<ToWorker, { type: 'start' }>).port; }
}

const ADMISSION = { url: 'https://play.example.com/t', certificate: 'AA==', relay: '/api/play', ticket: 't' };
let workers: FakeWorker[];
let post: ReturnType<typeof vi.fn<GameChannelOptions['post']>>;
let channel: GameChannel | null;

const settled = () => new Promise((resolve) => setTimeout(resolve, 20));
const posted = () => post.mock.calls.map(([message]) => message);

function create(over: Partial<GameChannelOptions> = {}) {
  channel = new GameChannel({
    selfId: 'ana',
    isPermitted: true,
    isDirectPermitted: false,
    post,
    isInCall: () => true,
    admit: async () => ADMISSION,
    people: () => ({ bob: { displayName: 'Bob', avatarUrl: null } }),
    holdShareBack: () => () => {},
    createWorker: () => {
      const worker = new FakeWorker();
      workers.push(worker);
      return worker as unknown as Worker;
    },
    ...over,
  });
  return channel;
}

beforeEach(() => {
  workers = [];
  post = vi.fn();
  channel = null;
});

afterEach(() => {
  channel?.close();
  workers.forEach((worker) => worker.port.close());
});

it.each([
  ['is not approved for it', { isPermitted: false }, 'not_permitted'],
  ['is played outside the call', { isInCall: () => false }, 'closed'],
] as const)('refuses a game that %s', (_, over, code) => {
  create(over).open('r1', true);

  expect(posted()).toEqual([expect.objectContaining({ type: 'host:realtime_opened', requestId: 'r1', ok: false, code })]);
  expect(workers).toEqual([]);
});

it('gives a game that asks for it the port, so that nothing passes through the page', async () => {
  create().open('r1', true);
  const [message, transfer] = post.mock.calls[0]!;
  const port = transfer![0] as MessagePort;
  const heard: unknown[] = [];
  port.onmessage = ({ data }) => heard.push(data);
  workers[0]!.port.postMessage({ type: 'host:realtime_state', state: 'connected', congested: false });
  await settled();

  expect(message).toMatchObject({ type: 'host:realtime_opened', ok: true, selfId: 'ana' });
  expect(heard).toHaveLength(1);
  expect(post).toHaveBeenCalledTimes(1);
  port.close();
});

it('hands everything on for a game that does not know ports', async () => {
  const opened = create();
  opened.open('r1', false);
  const heard: unknown[] = [];
  workers[0]!.port.onmessage = ({ data }) => heard.push(data);
  const send = { type: 'game:realtime_send', to: ['bob'], channel: 'fast', data: 'x' } as const;
  const got = { type: 'host:realtime_message', from: 'bob', channel: 'fast', data: 'y' };
  opened.send(send);
  workers[0]!.port.postMessage(got);
  await settled();

  expect(heard).toEqual([send]);
  expect(posted().at(-1)).toEqual(got);
});

it('gets a new ticket whenever the worker needs one, and says why there is none', async () => {
  const admit = vi.fn(async () => ADMISSION);
  let isInCall = true;
  create({ admit, isInCall: () => isInCall }).open('r1', true);

  workers[0]!.says({ type: 'admit' });
  await settled();
  admit.mockRejectedValueOnce(new Error('no network'));
  workers[0]!.says({ type: 'admit' });
  await settled();
  isInCall = false;
  workers[0]!.says({ type: 'admit' });
  await settled();

  const answers = workers[0]!.told.filter(({ type }) => type === 'admission');
  expect(answers).toEqual([ADMISSION, 'later', 'closed'].map((admission) => ({ type: 'admission', admission })));
});

it('starts again when the page of the game does, and answers an older game that asks twice', () => {
  const opened = create();
  opened.open('r1', false);
  opened.open('r2', false);
  expect(workers).toHaveLength(1);
  expect(workers[0]!.told.at(-1)).toEqual({ type: 'repeat' });

  opened.open('r3', true);
  expect(workers).toHaveLength(2);
  expect(workers[0]!.told.at(-1)).toEqual({ type: 'close' });
});

it('ends with the game and refuses what is sent after that', () => {
  const opened = create();
  opened.open('r1', false);
  opened.close();
  opened.close();
  opened.send({ type: 'game:realtime_send', to: ['bob'], channel: 'fast', data: 'x' });

  expect(posted().slice(1)).toEqual([
    { type: 'host:realtime_state', state: 'closed', congested: false },
    { type: 'host:realtime_error', code: 'closed' },
  ]);
  expect(workers[0]!.told.at(-1)).toEqual({ type: 'close' });
});

it('holds the own screen share back for as long as the game is connected', () => {
  const free = vi.fn();
  const holdShareBack = vi.fn(() => free);
  create({ holdShareBack }).open('r1', true);
  expect(holdShareBack).toHaveBeenCalledOnce();
  expect(free).not.toHaveBeenCalled();

  channel!.close();

  expect(free).toHaveBeenCalledOnce();
});
