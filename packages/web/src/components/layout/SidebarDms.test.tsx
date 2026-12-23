import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MemoryRouter, useLocation } from 'react-router-dom';
import type { DmChannel, User } from '@veyvox/shared';
import { api } from '../../api/client';
import { useAuthStore } from '../../stores/authStore';
import { useChatStore } from '../../stores/chatStore';
import { useContextMenuStore, type ContextMenuAction } from '../../stores/contextMenuStore';
import { useSidebarDmStore } from '../../stores/sidebarDmStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useUnreadCountStore } from '../../stores/unreadCountStore';
import { SidebarDms } from './SidebarDms';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({ setOutputDevice: vi.fn(), setVolume: vi.fn() }) } }));
vi.mock('../../hooks/useWebSocket', () => ({ wsSend: vi.fn() }));

const me = { id: 'me', username: 'me' } as User;
const dm = (id: string, name: string, status = 'online'): DmChannel => ({
  id, ownerId: null, members: [me, { id: `u-${id}`, username: name, displayName: name, status }],
}) as unknown as DmChannel;

function Route() { return <output data-testid="route">{useLocation().pathname}</output>; }
const mount = () => render(<MemoryRouter><SidebarDms /><Route /></MemoryRouter>);
const names = () => screen.queryAllByRole('button').map((button) => button.getAttribute('aria-label'));

beforeEach(() => {
  vi.restoreAllMocks();
  useAuthStore.setState({ user: me });
  useSpaceStore.setState({ dmChannels: [dm('a', 'Ana'), dm('b', 'Ben', 'dnd'), dm('c', 'Cleo')] });
  useChatStore.setState({ unreadChannels: new Set(), currentChannelId: null });
  useUnreadCountStore.getState().reset();
  useSidebarDmStore.getState().reset();
});

describe('SidebarDms', () => {
  it('shows the kept conversations in their order, then the unread ones', () => {
    useSidebarDmStore.getState().hydrate(['c', 'gone', 'b']);
    useChatStore.setState({ unreadChannels: new Set(['a', 'b']) });
    useUnreadCountStore.getState().hydrate({ a: 3, b: 120 });
    mount();
    expect(names()).toEqual(['Cleo', 'Ben', 'Ana']);
    expect(screen.getByText('3 unread direct messages')).toBeInTheDocument();
    expect(screen.getByText('99+')).toBeInTheDocument();
    expect(screen.getByText('Do Not Disturb')).toBeInTheDocument();
  });

  it('is empty with nothing kept and nothing unread', () => {
    mount();
    expect(names()).toEqual([]);
  });

  it('opens the conversation', () => {
    useSidebarDmStore.getState().hydrate(['b']);
    mount();
    fireEvent.click(screen.getByRole('button', { name: 'Ben' }));
    expect(screen.getByTestId('route')).toHaveTextContent('/channels/@me/b');
    expect(useChatStore.getState().currentChannelId).toBe('b');
  });

  it('removes one from its menu, and brings it back when the server refuses', async () => {
    const save = vi.spyOn(api.users, 'setSidebarDms').mockRejectedValue(new Error('offline'));
    useSidebarDmStore.getState().hydrate(['b', 'c']);
    mount();
    fireEvent.contextMenu(screen.getByRole('button', { name: 'Ben' }));
    const item = useContextMenuStore.getState().menu!.items[0] as ContextMenuAction;
    expect(item.label).toBe('Remove from sidebar');
    item.onClick();
    expect(save).toHaveBeenCalledWith(['c']);
    expect(useSidebarDmStore.getState().kept).toEqual(['c']);
    await vi.waitFor(() => expect(useSidebarDmStore.getState().kept).toEqual(['b', 'c']));
  });
});
