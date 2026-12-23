import { renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { DmChannel, FriendRequest } from '@veyvox/shared';
import { useChatStore } from '../stores/chatStore';
import { useSocialStore } from '../stores/socialStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUnreadCountStore } from '../stores/unreadCountStore';
import { useAppBadgeCount } from './useAppBadgeCount';

vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

describe('the app badge', () => {
  it('counts direct messages, mentions and friend requests, not everything unread', () => {
    useSpaceStore.setState({ dmChannels: [{ id: 'dm' }, { id: 'uncounted' }, { id: 'read' }] as DmChannel[] });
    useChatStore.setState({ unreadChannels: new Set(['dm', 'uncounted', 'mentioned', 'busy']) });
    useUnreadCountStore.getState().hydrate({ dm: 4, read: 9, mentioned: 20, busy: 50 }, { mentioned: 2, busy: 0, read: 7 });
    useSocialStore.setState({ requests: [
      { id: 'in', fromId: 'a', toId: 'me', status: 'pending', user: { id: 'a' } },
      { id: 'out', fromId: 'me', toId: 'b', status: 'pending', user: { id: 'b' } },
    ] as unknown as FriendRequest[] });
    // 4 direct messages, 1 for the conversation not counted yet, 2 mentions, 1 request.
    expect(renderHook(() => useAppBadgeCount()).result.current).toBe(8);
  });
});
