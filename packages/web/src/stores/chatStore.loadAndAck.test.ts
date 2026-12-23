import { describe, it, expect, beforeEach, vi } from 'vitest';
import type { MessageWithUser, User } from '@veyvox/shared';

const wsSend = vi.fn();
vi.mock('../hooks/useWebSocket', () => ({
  wsSend: (...args: unknown[]) => wsSend(...args),
  wsSendAll: vi.fn(),
}));

vi.mock('../audio/AudioManager', () => ({
  AudioManager: {
    getInstance: vi.fn().mockReturnValue({
      setOutputDevice: vi.fn(),
      setVolume: vi.fn(),
    }),
  },
}));

const channelsMessages = vi.fn();
vi.mock('../api/client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../api/client')>()),
  api: {
    channels: {
      messages: (...args: unknown[]) => channelsMessages(...args),
      messagesAround: vi.fn(),
    },
  },
}));

import { useChatStore } from './chatStore';
import { useSpaceStore } from './spaceStore';

const A = 'chan-a';
const B = 'chan-b';

const author = { id: 'u1', username: 'mira', displayName: null, avatar: null, createdAt: 1 } as unknown as User;

function msg(id: string, channelId = A): MessageWithUser {
  return {
    id,
    channelId,
    userId: 'u1',
    replyToId: null,
    content: `message ${id}`,
    editedAt: null,
    createdAt: Number(id),
    user: author,
    attachments: [],
    embeds: [],
    reactions: [],
  };
}

beforeEach(() => {
  wsSend.mockReset();
  channelsMessages.mockReset();
  useSpaceStore.setState({ spaceChannelIndex: new Map([[A, { spaceId: 's', type: 'text' }], [B, { spaceId: 's', type: 'text' }]]), dmChannels: [] });
  useChatStore.setState({
    messages: new Map(),
    hasMore: new Map(),
    loadStates: new Map(),
    readStates: new Map(),
    unreadChannels: new Set(),
    detachedChannels: new Map(),
  });
});

describe('per-channel load state', () => {
  it('marks only the channel being loaded as loading', async () => {
    let resolve: (m: MessageWithUser[]) => void = () => {};
    channelsMessages.mockReturnValue(new Promise<MessageWithUser[]>((r) => { resolve = r; }));

    const load = useChatStore.getState().loadMessages(A);
    expect(useChatStore.getState().loadStates.get(A)).toEqual({ status: 'loading' });
    expect(useChatStore.getState().loadStates.has(B)).toBe(false);

    resolve([msg('1')]);
    await load;
    expect(useChatStore.getState().loadStates.has(A)).toBe(false);
  });

  it('keeps a failure on the channel that failed, with its error', async () => {
    const error = new Error('network down');
    channelsMessages.mockRejectedValue(error);

    expect(await useChatStore.getState().loadMessages(A)).toBe(false);

    expect(useChatStore.getState().loadStates.get(A)).toEqual({ status: 'failed', error });
    expect(useChatStore.getState().loadStates.has(B)).toBe(false);
  });

  it('waits on a channel no listing names, and loads it once one does', async () => {
    const unknown = 'chan-unknown';
    channelsMessages.mockResolvedValue([msg('1', unknown)]);

    expect(await useChatStore.getState().loadMessages(unknown)).toBe(false);
    expect(useChatStore.getState().loadStates.get(unknown)).toEqual({ status: 'waiting' });
    expect(channelsMessages).not.toHaveBeenCalled();

    useSpaceStore.setState({ spaceChannelIndex: new Map([[A, { spaceId: 's', type: 'text' }], [B, { spaceId: 's', type: 'text' }], [unknown, { spaceId: 's', type: 'text' }]]) });
    const load = useChatStore.getState().loadMessages(unknown);
    expect(useChatStore.getState().loadStates.get(unknown)).toEqual({ status: 'loading' });
    expect(await load).toBe(true);
    expect(useChatStore.getState().loadStates.has(unknown)).toBe(false);
    expect(useChatStore.getState().messages.get(unknown)?.map((m) => m.id)).toEqual(['1']);
  });

  it('clears the failure when a retry succeeds', async () => {
    channelsMessages.mockRejectedValueOnce(new Error('network down')).mockResolvedValueOnce([msg('1')]);

    await useChatStore.getState().loadMessages(A);
    expect(await useChatStore.getState().loadMessages(A, true)).toBe(true);

    expect(useChatStore.getState().loadStates.has(A)).toBe(false);
    expect(useChatStore.getState().messages.get(A)?.map((m) => m.id)).toEqual(['1']);
  });
});

describe('history the cap dropped', () => {
  const page = (from: number, to: number): MessageWithUser[] => Array.from({ length: to - from + 1 }, (_, i) => msg(String(from + i)));

  it('can be paged back in after a fully loaded channel outgrows the cap', async () => {
    useChatStore.setState({ messages: new Map([[A, page(1001, 1200)]]), hasMore: new Map([[A, false]]) });

    useChatStore.getState().addRealtimeMessage(A, msg('1201'));

    expect(useChatStore.getState().hasMore.get(A)).toBe(true);
    channelsMessages.mockResolvedValue([msg('1001')]);
    await useChatStore.getState().loadMoreMessages(A);
    expect(channelsMessages).toHaveBeenCalledWith(A, '1002', 50);
    expect(useChatStore.getState().messages.get(A)?.[0]?.id).toBe('1001');
  });

  it('leaves a channel nobody opened unloaded', () => {
    useChatStore.setState({ messages: new Map([[A, page(1001, 1200)]]) });
    useChatStore.getState().addRealtimeMessage(A, msg('1201'));
    expect(useChatStore.getState().hasMore.has(A)).toBe(false);
  });

  it('drops an older page for a cache that was replaced while it loaded', async () => {
    let answer: (page: MessageWithUser[]) => void = () => {};
    channelsMessages.mockReturnValue(new Promise<MessageWithUser[]>((resolve) => { answer = resolve; }));
    useChatStore.setState({ messages: new Map([[A, page(100, 110)]]), hasMore: new Map([[A, true]]) });

    const load = useChatStore.getState().loadMoreMessages(A);
    useChatStore.setState({ messages: new Map([[A, page(500, 510)]]) });
    answer([msg('99')]);

    expect(await load).toBe(false);
    expect(useChatStore.getState().messages.get(A)?.[0]?.id).toBe('500');
  });
});

describe('read states only move forward', () => {
  it('does not ack a detached window', () => {
    useChatStore.setState({
      messages: new Map([[A, [msg('100'), msg('101')]]]),
      detachedChannels: new Map([[A, []]]),
      readStates: new Map([[A, '90']]),
      unreadChannels: new Set([A]),
    });

    useChatStore.getState().ackChannel(A);

    expect(wsSend).not.toHaveBeenCalled();
    expect(useChatStore.getState().readStates.get(A)).toBe('90');
    expect(useChatStore.getState().unreadChannels.has(A)).toBe(true);
  });

  it('does not move the read position back when the cache ends before it', () => {
    useChatStore.setState({
      messages: new Map([[A, [msg('100'), msg('101')]]]),
      readStates: new Map([[A, '150']]),
    });

    useChatStore.getState().ackChannel(A);

    expect(useChatStore.getState().readStates.get(A)).toBe('150');
    expect(wsSend).not.toHaveBeenCalled();
  });

  it('acks the newest loaded message when it is past the read position', () => {
    useChatStore.setState({
      messages: new Map([[A, [msg('100'), msg('101')]]]),
      readStates: new Map([[A, '90']]),
      unreadChannels: new Set([A]),
    });

    useChatStore.getState().ackChannel(A);

    expect(wsSend).toHaveBeenCalledWith({ type: 'channel_ack', channelId: A, messageId: '101' });
    expect(useChatStore.getState().readStates.get(A)).toBe('101');
    expect(useChatStore.getState().unreadChannels.has(A)).toBe(false);
  });

  it('ignores an ack echo older than the read position', () => {
    useChatStore.setState({ readStates: new Map([[A, '150']]), unreadChannels: new Set() });

    useChatStore.getState().onChannelAck(A, '120');

    expect(useChatStore.getState().readStates.get(A)).toBe('150');
  });

  it('takes a newer ack from another session', () => {
    useChatStore.setState({ readStates: new Map([[A, '150']]), unreadChannels: new Set([A]) });

    useChatStore.getState().onChannelAck(A, '160');

    expect(useChatStore.getState().readStates.get(A)).toBe('160');
    expect(useChatStore.getState().unreadChannels.has(A)).toBe(false);
  });
});
