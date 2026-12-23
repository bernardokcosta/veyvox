import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MemberWithUser, MessageWithUser, Role, User } from '@veyvox/shared';
import { useAuthStore } from '../../stores/authStore';
import { useChatStore } from '../../stores/chatStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useTransferStore } from '../../stores/transferStore';

vi.mock('../../hooks/useWebSocket', () => ({ wsSend: vi.fn(() => true) }));
vi.mock('./EmojiPicker', () => ({ EmojiPicker: () => null }));
vi.mock('../../audio/AudioManager', () => ({
  AudioManager: { getInstance: vi.fn().mockReturnValue({ setOutputDevice: vi.fn(), setVolume: vi.fn() }) },
}));
// Called once per render of a row, and by nothing else.
const rendered: string[] = [];
vi.mock('./useAuthorMenu', () => ({
  useAuthorMenu: ({ authorId }: { authorId: string }) => { rendered.push(authorId); return () => {}; },
}));

import { Message } from './Message';

/**
 * A list holds up to 200 rows, and presence, uploads and typing change stores
 * many times a minute: a row re-renders only for what it shows.
 */

const makeUser = (id: string): User => ({
  id, username: id, displayName: null, avatar: null, banner: null, accentColor: null, avatarColor: null,
  bio: null, status: 'online', customStatus: null, isAdmin: false, createdAt: 1,
});
const makeMember = (userId: string, over: Partial<MemberWithUser> = {}): MemberWithUser => ({
  spaceId: 'space-1', userId, nickname: null, joinedAt: 1, roles: [], user: makeUser(userId), ...over,
} as MemberWithUser);
const makeMessage = (id: string, userId: string): MessageWithUser => ({
  id, channelId: 'chan-1', userId, replyToId: null, content: `text ${id}`, type: 'user', editedAt: null,
  createdAt: Date.now(), user: makeUser(userId), attachments: [], embeds: [], reactions: [], replyTo: null,
} as unknown as MessageWithUser);

/** The list's row loop: every store change of messages maps the rows again. */
function Rows() {
  const messages = useChatStore((s) => s.messages.get('chan-1')) ?? [];
  return <>{messages.map((message) => (
    <Message key={message.id} message={message} isCompact={false} isFirstInGroup previousMessageId={null} />
  ))}</>;
}

beforeEach(() => {
  useAuthStore.setState({ user: makeUser('me') });
  useSpaceStore.setState({
    currentSpaceId: 'space-1',
    spaces: [{ id: 'space-1', ownerId: 'owner' } as never],
    members: ['me', 'ann', 'bob', 'cat'].map((id) => makeMember(id)),
    channelPermissions: new Map([['chan-1', String(0xffff)]]),
    channelToSpaceMap: new Map([['chan-1', 'space-1']]),
    userViews: new Map(['ann', 'bob', 'cat'].map((id) => [id, { user: makeUser(id), updatedAt: 1 }])),
  });
  useChatStore.setState({ messages: new Map([['chan-1', [makeMessage('1', 'ann'), makeMessage('2', 'bob')]]]) });
  render(<Rows />);
  rendered.length = 0;
});

afterEach(() => {
  vi.useRealTimers();
  useSpaceStore.getState().reset();
  useChatStore.getState().clearAllMessages();
  useTransferStore.setState({ transfers: new Map() });
  useAuthStore.setState({ user: null });
});

describe('what re-renders a message row', () => {
  it('leaves every row alone when somebody else comes online or an upload advances', () => {
    act(() => useSpaceStore.getState().updateMemberPresence('cat', 'idle'));
    act(() => useTransferStore.setState({ transfers: new Map() }));
    act(() => useSpaceStore.setState((s) => ({ channelPermissions: new Map([...s.channelPermissions, ['other', '1']]) })));
    act(() => useChatStore.getState().setEditingMessage('nothing-here'));
    expect(rendered).toEqual([]);
  });

  it('renders only the new row when a message arrives, also from an author already on screen', () => {
    act(() => {
      useSpaceStore.getState().upsertUserView(makeUser('ann'));
      useChatStore.getState().addRealtimeMessage('chan-1', makeMessage('3', 'ann'));
    });
    expect(screen.getByText('text 3')).toBeInTheDocument();
    expect(rendered).toEqual(['ann']);
  });

  it('renders the rows of an author whose nickname or name colour changed, and only those', () => {
    const role = { id: 'r1', name: 'Mods', color: '#112233', position: 1 } as unknown as Role;
    act(() => useSpaceStore.setState((s) => ({
      members: s.members.map((m) => (m.userId === 'ann' ? { ...m, nickname: 'Annie', roles: [role] } : m)),
    })));
    expect(new Set(rendered)).toEqual(new Set(['ann']));
    expect(screen.getByText('Annie')).toHaveStyle({ color: '#112233' });
  });

  it('renames "Today" when the day changes with nothing else happening', () => {
    cleanup();
    vi.useFakeTimers({ now: new Date(2026, 0, 5, 23, 59, 0) });
    useChatStore.setState({ messages: new Map([['chan-1', [makeMessage('9', 'bob')]]]) });
    const view = render(<Rows />);
    expect(view.container.textContent).toContain('Today');
    act(() => { vi.advanceTimersByTime(61_000); });
    expect(view.container.textContent).toContain('Yesterday');
    view.unmount();
  });
});
