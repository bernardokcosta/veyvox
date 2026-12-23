import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { User } from '@veyvox/shared';

vi.mock('../hooks/useWebSocket', () => ({ wsSend: vi.fn() }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({ setOutputDevice: vi.fn(), setVolume: vi.fn() }) } }));
type Body = { content: string; clientId: string };
const { send, repeat } = vi.hoisted(() => ({
  send: vi.fn<(channelId: string, body: Body) => Promise<void>>(),
  repeat: vi.fn<(channelId: string, body: Body) => Promise<void>>(),
}));
vi.mock('../api/client', async (original) => ({
  ...await original<typeof import('../api/client')>(),
  api: { channels: { sendMessage: send, sendMessageReceipt: repeat }, dm: { sendMessage: send, sendMessageReceipt: repeat } },
}));

import { HttpError } from '../api/client';
import { useAuthStore } from './authStore';
import { useChatStore } from './chatStore';
import { notePendingReady, startPendingMessageOrchestrator } from './pendingMessageRehydrate';
import { usePendingMessageStore } from './pendingMessageStore';
import { useSpaceStore } from './spaceStore';

/** A text send nobody answered: queued under its key, repeated, never written twice, never lost. */

const CHANNEL = 'native-channel';
const makeUser = (id: string): User => ({ id, username: id, displayName: null, avatar: null, banner: null, accentColor: null,
  avatarColor: null, bio: null, status: 'online', customStatus: null, isAdmin: false, createdAt: 1 });
const queued = () => usePendingMessageStore.getState().listForChannel(CHANNEL);
const optimistic = () => useChatStore.getState().messages.get(CHANNEL) ?? [];
const say = (content: string) => useChatStore.getState().sendMessage(CHANNEL, content);
const settle = () => new Promise<void>((resolve) => { setTimeout(resolve, 0); });
const unreachable = () => Promise.reject(new TypeError('Failed to fetch'));
let online = true;
let stop: () => void;

beforeEach(() => {
  online = true;
  vi.spyOn(navigator, 'onLine', 'get').mockImplementation(() => online);
  send.mockReset(); repeat.mockReset();
  useAuthStore.setState({ user: makeUser('me') });
  useSpaceStore.getState().reset();
  useChatStore.getState().clearAllMessages();
  useSpaceStore.getState().upsertChannel({ id: CHANNEL, spaceId: 's', name: 'native', type: 'text', topic: null, position: 0, categoryId: null, createdAt: 1 }, 's');
  usePendingMessageStore.setState({ bubbles: new Map(), idempotentSends: true });
  stop = startPendingMessageOrchestrator();
});
afterEach(() => {
  stop();
  usePendingMessageStore.setState({ bubbles: new Map(), idempotentSends: false });
  vi.restoreAllMocks();
  useAuthStore.setState({ user: null });
});

describe('a text send with no answer', () => {
  it('is repeated under the same key and settles, without giving the draft back', async () => {
    send.mockImplementation(unreachable);
    repeat.mockResolvedValue(undefined);

    await expect(say('hello')).resolves.toBeUndefined();
    await settle();

    expect(optimistic()).toEqual([]);
    expect(repeat).toHaveBeenCalledExactlyOnceWith(CHANNEL, expect.objectContaining({ content: 'hello', clientId: send.mock.calls[0]![1].clientId }));
    expect(queued()).toEqual([]);
  });

  it('waits offline and goes out in the order it was written once the connection is ready', async () => {
    online = false;
    send.mockImplementation(unreachable);
    await say('first');
    await say('second');
    expect(queued().map((b) => [b.content, b.state])).toEqual([['first', 'failed'], ['second', 'failed']]);
    expect(repeat).not.toHaveBeenCalled();

    online = true;
    let answerFirst: () => void = () => {};
    repeat.mockImplementationOnce(() => new Promise<void>((resolve) => { answerFirst = resolve; })).mockResolvedValue(undefined);
    notePendingReady();
    window.dispatchEvent(new Event('online'));
    await settle();
    expect(repeat.mock.calls.map(([, body]) => body.content)).toEqual(['first']);
    answerFirst();
    await settle();

    expect(repeat.mock.calls.map(([, body]) => body.content)).toEqual(['first', 'second']);
    expect(queued()).toEqual([]);
  });

  it('stops repeating on its own after three occasions, and leaves an old one to the user', async () => {
    online = false;
    send.mockImplementation(unreachable);
    repeat.mockImplementation(unreachable);
    await say('hello');
    for (let i = 0; i < 5; i++) { notePendingReady(); await settle(); }
    expect(repeat).toHaveBeenCalledTimes(3);
    expect(queued()[0]?.state).toBe('failed');

    await say('older');
    vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 16 * 60_000);
    notePendingReady(); await settle();
    expect(repeat).toHaveBeenCalledTimes(3);

    // Retry on the row.
    repeat.mockResolvedValue(undefined);
    usePendingMessageStore.getState().markSending(queued()[0]!.clientId);
    await settle();
    expect(queued().map((b) => b.content)).toEqual(['older']);
  });

  it('is over when its message was stored and deleted meanwhile', async () => {
    send.mockImplementation(unreachable);
    repeat.mockRejectedValue(new HttpError(404, 'gone', undefined, 'message_not_found'));
    await say('hello'); await settle();
    expect(queued()).toEqual([]);
  });

  it('is not repeated once the server refuses it', async () => {
    send.mockRejectedValue(new HttpError(502, 'bad gateway'));
    repeat.mockRejectedValue(new HttpError(403, 'no'));
    await say('hello'); await settle();
    notePendingReady(); await settle();
    expect(repeat).toHaveBeenCalledTimes(1);
    expect(queued()[0]).toMatchObject({ state: 'failed', refused: true });
  });
});

describe('the composer gets its draft back', () => {
  it('when the server refused the send', async () => {
    send.mockRejectedValue(new HttpError(403, 'no'));
    await expect(say('hello')).rejects.toThrow('no');
    expect(queued()).toEqual([]);
  });

  it('when the server does not recognise repeats, which could then write it twice', async () => {
    usePendingMessageStore.getState().setIdempotentSends(false);
    send.mockImplementation(unreachable);
    await expect(say('hello')).rejects.toThrow('Failed to fetch');
    expect(queued()).toEqual([]);
  });
});

it('never queues a send for the account that signed in while it was in flight', async () => {
  let lose: (error: Error) => void = () => {};
  send.mockImplementation(() => new Promise((_resolve, reject) => { lose = reject; }));
  const sending = say('private');
  useChatStore.getState().clearAllMessages();
  useAuthStore.setState({ user: makeUser('other') });
  lose(new TypeError('Failed to fetch'));
  await expect(sending).rejects.toThrow();
  expect([...usePendingMessageStore.getState().bubbles.values()].flat()).toEqual([]);
});
