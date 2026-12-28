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
import { useContextMenuStore, type ContextMenuAction } from '../../stores/contextMenuStore';
import { useSpaceStore, type SpaceWithMyRoles } from '../../stores/spaceStore';
import { useUIStore } from '../../stores/uiStore';
import { MobileSpacesScreen } from './MobileSpacesScreen';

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

function renderScreen() {
  return render(
    <MemoryRouter initialEntries={['/channels/@me']}>
      <MobileSpacesScreen />
    </MemoryRouter>,
  );
}

function openSpaceMenu(container: HTMLElement): void {
  const button = container.querySelector('button[data-context-menu]');
  if (!button) throw new Error('space rail has no space button');
  fireEvent.contextMenu(button);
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
  useSpaceStore.setState({
    spaces: [SPACE],
    currentSpaceId: null,
    lastSelectedSpaceId: null,
    channels: [],
    dmChannels: [],
    folders: [],
    spaceLayout: [{ t: 's', id: SPACE.id }],
  });
  useUIStore.setState({ isMobile: true, toasts: [] });
  useContextMenuStore.getState().close();
  writeText.mockReset().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
});

afterEach(() => {
  __resetHomeInstanceInfoForTests();
  useAuthStore.setState({ user: { id: 'u1', username: 'alice', displayName: null, avatar: null, avatarColor: null, bio: null, pronouns: null, customStatus: null, banner: null, isAdmin: false, status: 'online', createdAt: 0 } });
  useSettingsStore.setState({ isAdmin: false });
  useSpaceStore.setState({ generateInvite: realGenerateInvite });
});

describe('MobileSpacesScreen space menu: Invite People', () => {
  it('keeps create/join actions but offers no discovery in the add sheet', () => {
    const { container } = renderScreen();
    const add = container.querySelector('path[d="M12 4.5v15m7.5-7.5h-15"]')?.closest('button');
    if (!add) throw new Error('Add-space button missing');
    fireEvent.click(add);
    expect(screen.getByRole('button', { name: 'Create Space' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Join Space' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Explore Spaces' })).toBeNull();
  });
  it('hides Create Space in the add sheet for non-admins when spaceCreationOpen is false, but keeps it for admins', async () => {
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
    const { container, unmount } = renderScreen();
    await waitFor(() => expect(api.instance.info).toHaveBeenCalled());
    const add = container.querySelector('path[d="M12 4.5v15m7.5-7.5h-15"]')?.closest('button');
    if (!add) throw new Error('Add-space button missing');
    fireEvent.click(add);
    expect(screen.queryByRole('button', { name: 'Create Space' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Join Space' })).toBeInTheDocument();
    unmount();

    useAuthStore.setState({ user: { id: 'u1', username: 'admin', displayName: null, avatar: null, avatarColor: null, bio: null, pronouns: null, customStatus: null, banner: null, isAdmin: true, status: 'online', createdAt: 0 } });
    useSettingsStore.setState({ isAdmin: true });
    const adminRender = renderScreen();
    const adminAdd = adminRender.container.querySelector('path[d="M12 4.5v15m7.5-7.5h-15"]')?.closest('button');
    fireEvent.click(adminAdd!);
    expect(screen.getByRole('button', { name: 'Create Space' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Join Space' })).toBeInTheDocument();
  });
  it('shows a native permission refusal without copying a link', async () => {
    __resetHomeInstanceInfoForTests();
  useAuthStore.setState({ user: { id: 'u1', username: 'alice', displayName: null, avatar: null, avatarColor: null, bio: null, pronouns: null, customStatus: null, banner: null, isAdmin: false, status: 'online', createdAt: 0 } });
  useSettingsStore.setState({ isAdmin: false });
  useSpaceStore.setState({
      generateInvite: vi.fn().mockRejectedValue(
        new HttpError(403, 'Forbidden', undefined, 'forbidden'),
      ),
    });
    const { container } = renderScreen();
    openSpaceMenu(container);
    await act(async () => { menuAction('invite').onClick(); });
    await waitFor(() => expect(lastToast()?.message).toBe('You are not allowed to do that.'));
    expect(lastToast()?.type).toBe('warning');
    expect(writeText).not.toHaveBeenCalled();
  });

  it('copies the link of a space joined by request and says where it leads', async () => {
    __resetHomeInstanceInfoForTests();
  useAuthStore.setState({ user: { id: 'u1', username: 'alice', displayName: null, avatar: null, avatarColor: null, bio: null, pronouns: null, customStatus: null, banner: null, isAdmin: false, status: 'online', createdAt: 0 } });
  useSettingsStore.setState({ isAdmin: false });
  useSpaceStore.setState({ generateInvite: vi.fn().mockResolvedValue('abc123') });
    const { container } = renderScreen();
    openSpaceMenu(container);
    await act(async () => { menuAction('invite').onClick(); });
    await waitFor(() => expect(lastToast()?.type).toBe('success'));
    expect(lastToast()?.message).toBe('Invite link copied. People who open it can ask to join.');
    expect(writeText).toHaveBeenCalledWith(`${window.location.origin}/join/abc123`);
  });

  it('copies the link of a public space with the plain confirmation', async () => {
    __resetHomeInstanceInfoForTests();
  useAuthStore.setState({ user: { id: 'u1', username: 'alice', displayName: null, avatar: null, avatarColor: null, bio: null, pronouns: null, customStatus: null, banner: null, isAdmin: false, status: 'online', createdAt: 0 } });
  useSettingsStore.setState({ isAdmin: false });
  useSpaceStore.setState({ spaces: [{ ...SPACE, visibility: 'public' }], generateInvite: vi.fn().mockResolvedValue('abc123') });
    const { container } = renderScreen();
    openSpaceMenu(container);
    await act(async () => { menuAction('invite').onClick(); });
    await waitFor(() => expect(lastToast()?.type).toBe('success'));
    expect(lastToast()?.message).toBe('Invite link copied to clipboard');
    expect(writeText).toHaveBeenCalledWith(`${window.location.origin}/join/abc123`);
  });

  it('keeps the generic text when the failure has no code', async () => {
    __resetHomeInstanceInfoForTests();
  useAuthStore.setState({ user: { id: 'u1', username: 'alice', displayName: null, avatar: null, avatarColor: null, bio: null, pronouns: null, customStatus: null, banner: null, isAdmin: false, status: 'online', createdAt: 0 } });
  useSettingsStore.setState({ isAdmin: false });
  useSpaceStore.setState({ generateInvite: vi.fn().mockRejectedValue(new HttpError(502, 'Bad Gateway')) });
    const { container } = renderScreen();
    openSpaceMenu(container);
    await act(async () => { menuAction('invite').onClick(); });
    await waitFor(() => expect(lastToast()?.message).toBe('Failed to generate invite'));
  });

  it('keeps the generic text when the clipboard write fails', async () => {
    __resetHomeInstanceInfoForTests();
  useAuthStore.setState({ user: { id: 'u1', username: 'alice', displayName: null, avatar: null, avatarColor: null, bio: null, pronouns: null, customStatus: null, banner: null, isAdmin: false, status: 'online', createdAt: 0 } });
  useSettingsStore.setState({ isAdmin: false });
  useSpaceStore.setState({ generateInvite: vi.fn().mockResolvedValue('abc123') });
    writeText.mockRejectedValue(new DOMException('Document is not focused.', 'NotAllowedError'));
    const { container } = renderScreen();
    openSpaceMenu(container);
    await act(async () => { menuAction('invite').onClick(); });
    await waitFor(() => expect(lastToast()?.message).toBe('Failed to generate invite'));
  });
  it('does not copy a pending invite after replacement of the native session', async () => {
    let finish!: (code: string) => void;
    useSpaceStore.setState({ generateInvite: vi.fn().mockReturnValueOnce(new Promise(resolve => { finish = resolve; })) });
    const { container } = renderScreen(); openSpaceMenu(container); const pending = menuAction('invite').onClick();
    act(() => useAuthStore.setState(s => ({ sessionRevision: s.sessionRevision + 1 })));
    await act(async () => { finish('old-code'); await pending; }); expect(writeText).not.toHaveBeenCalled(); expect(lastToast()).toBeUndefined();
  });
});
