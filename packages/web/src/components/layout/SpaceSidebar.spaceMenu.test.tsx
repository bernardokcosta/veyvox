import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

// Stub AudioManager to avoid AudioWorkletNode reference error in jsdom.
// Reached transitively via the stores.
vi.mock('../../audio/AudioManager', () => ({
  AudioManager: {
    getInstance: vi.fn().mockReturnValue({
      setOutputDevice: vi.fn(),
      setVolume: vi.fn(),
    }),
  },
}));

import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { HttpError, api } from '../../api/client';
import { __resetHomeInstanceInfoForTests } from '../../hooks/useHomeInstanceInfo';
import { useAuthStore } from '../../stores/authStore';
import { useSettingsStore } from '../../stores/settingsStore';
import { useChatStore } from '../../stores/chatStore';
import { useContextMenuStore, type ContextMenuAction } from '../../stores/contextMenuStore';
import { useSpaceStore, type SpaceWithMyRoles } from '../../stores/spaceStore';
import { useUIStore } from '../../stores/uiStore';
import { SpaceSidebar } from './SpaceSidebar';

const SPACE: SpaceWithMyRoles = {
  id: 'space-1',
  name: 'Kobold',
  icon: null,
  banner: null,
  avatarColor: null,
  ownerId: 'someone-else',
  inviteCode: null,
  visibility: 'request',
  description: null,
  createdAt: 0,
};

const realGenerateInvite = useSpaceStore.getState().generateInvite;
const writeText = vi.fn<(text: string) => Promise<void>>();

function renderSidebar() {
  return render(
    <MemoryRouter initialEntries={['/channels/@me']}>
      <SpaceSidebar />
    </MemoryRouter>,
  );
}

function openSpaceMenu(): void {
  // A space without an icon shows its first letter; the menu handler sits on
  // the item's wrapper, so the event bubbles to it from there.
  fireEvent.contextMenu(screen.getByText(SPACE.name.charAt(0)));
}

function menuAction(key: string): ContextMenuAction {
  const item = useContextMenuStore.getState().menu?.items.find((i) => i.key === key);
  if (!item || item.type !== 'action') throw new Error(`space menu has no "${key}" action`);
  return item;
}

function lastToast(): { message: string; type: string } | undefined {
  return useUIStore.getState().toasts.at(-1);
}

beforeEach(() => {
  __resetHomeInstanceInfoForTests();
  useAuthStore.setState({ user: { id: 'u1', username: 'alice', displayName: null, avatar: null, avatarColor: null, bio: null, pronouns: null, customStatus: null, banner: null, isAdmin: false, status: 'online', createdAt: 0 } });
  useSettingsStore.setState({ isAdmin: false });
  useChatStore.setState({ currentChannelId: null });
  useSpaceStore.setState({ spaces: [SPACE], currentSpaceId: null, channels: [], dmChannels: [], folders: [], spaceLayout: [{ t: 's', id: SPACE.id }] });
  useUIStore.setState({ showDms: true, isMobile: false, toasts: [] });
  useContextMenuStore.getState().close();
  writeText.mockReset().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
});

afterEach(() => {
  useSpaceStore.setState({ generateInvite: realGenerateInvite });
});

describe('SpaceSidebar space menu: Invite People', () => {
  it('shows a native permission refusal without copying a link', async () => {
    useSpaceStore.setState({
      generateInvite: vi.fn().mockRejectedValue(
        new HttpError(403, 'Forbidden', undefined, 'forbidden'),
      ),
    });
    renderSidebar();
    openSpaceMenu();
    await act(async () => { menuAction('invite').onClick(); });
    await waitFor(() => expect(lastToast()?.message).toBe('You are not allowed to do that.'));
    expect(lastToast()?.type).toBe('warning');
    expect(writeText).not.toHaveBeenCalled();
  });

  it('copies the link of a space joined by request and says where it leads', async () => {
    useSpaceStore.setState({ generateInvite: vi.fn().mockResolvedValue('abc123') });
    renderSidebar();
    openSpaceMenu();
    await act(async () => { menuAction('invite').onClick(); });
    await waitFor(() => expect(lastToast()?.type).toBe('success'));
    expect(lastToast()?.message).toBe('Invite link copied. People who open it can ask to join.');
    expect(writeText).toHaveBeenCalledWith(`${window.location.origin}/join/abc123`);
  });

  it('copies the link of a public space with the plain confirmation', async () => {
    useSpaceStore.setState({ spaces: [{ ...SPACE, visibility: 'public' }], generateInvite: vi.fn().mockResolvedValue('abc123') });
    renderSidebar();
    openSpaceMenu();
    await act(async () => { menuAction('invite').onClick(); });
    await waitFor(() => expect(lastToast()?.type).toBe('success'));
    expect(lastToast()?.message).toBe('Invite link copied to clipboard');
    expect(writeText).toHaveBeenCalledWith(`${window.location.origin}/join/abc123`);
  });

  it('keeps the generic text when the failure has no code', async () => {
    useSpaceStore.setState({ generateInvite: vi.fn().mockRejectedValue(new HttpError(502, 'Bad Gateway')) });
    renderSidebar();
    openSpaceMenu();
    await act(async () => { menuAction('invite').onClick(); });
    await waitFor(() => expect(lastToast()?.message).toBe('Failed to generate invite'));
  });

  it('keeps the generic text when the clipboard write fails', async () => {
    useSpaceStore.setState({ generateInvite: vi.fn().mockResolvedValue('abc123') });
    writeText.mockRejectedValue(new DOMException('Document is not focused.', 'NotAllowedError'));
    renderSidebar();
    openSpaceMenu();
    await act(async () => { menuAction('invite').onClick(); });
    await waitFor(() => expect(lastToast()?.message).toBe('Failed to generate invite'));
  });
  it('does not copy an earlier session invite or show its toast in a replacement session', async () => {
    let finish!: (code: string) => void;
    useSpaceStore.setState({ generateInvite: vi.fn().mockReturnValueOnce(new Promise(resolve => { finish = resolve; })) });
    renderSidebar(); openSpaceMenu(); const pending = menuAction('invite').onClick();
    act(() => useAuthStore.setState(s => ({ sessionRevision: s.sessionRevision + 1 })));
    await act(async () => { finish('old-code'); await pending; }); expect(writeText).not.toHaveBeenCalled(); expect(lastToast()).toBeUndefined();
  });

});

describe('SpaceSidebar space menu: Notification settings', () => {
  it('opens the dialog at the document body, outside the space strip', () => {
    const { container } = renderSidebar();
    openSpaceMenu();
    act(() => { menuAction('notifications').onClick(); });
    const heading = screen.getByRole('heading', { name: /Kobold/ });
    const strip = container.querySelector('nav');
    expect(strip).not.toBeNull();
    expect(strip).not.toContainElement(heading);
    expect(heading.closest('.fixed')?.parentElement).toBe(document.body);
  });

  it('hides Create a Space for non-admins when spaceCreationOpen is false, keeping Join a Space, and keeps it for admins', async () => {
    vi.spyOn(api.instance, 'info').mockResolvedValue({
      name: 'Garden',
      version: '1.0.0',
      registrationOpen: true,
      spaceCreationOpen: false,
      instanceId: 'id-1',
      sourceCodeUrl: 'https://example.com',
      commit: null,
      maxStickerSizeMb: 2,
    });
    const { unmount } = renderSidebar();
    await waitFor(() => expect(screen.queryByTitle('Add a Space')).toBeNull());
    expect(screen.getByTitle('Join a Space')).toBeInTheDocument();
    unmount();

    useAuthStore.setState({ user: { id: 'u1', username: 'admin', displayName: null, avatar: null, avatarColor: null, bio: null, pronouns: null, customStatus: null, banner: null, isAdmin: true, status: 'online', createdAt: 0 } });
    useSettingsStore.setState({ isAdmin: true });
    renderSidebar();
    expect(screen.getByTitle('Add a Space')).toBeInTheDocument();
    expect(screen.getByTitle('Join a Space')).toBeInTheDocument();
  });
});
