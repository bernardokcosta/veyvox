import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { DEFAULT_SOUNDBOARD_SETTINGS } from '@veyvox/shared/src/soundboard';
import { PermissionBits, permissionsToString } from '@veyvox/shared/src/permissions';
import { SoundboardLibrary } from './SoundboardLibrary';
import { useSpaceStore } from '../../stores/spaceStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { useAuthStore } from '../../stores/authStore';
import { soundboardKey, useSoundboardPreferences, useSoundboardStore } from '../../stores/soundboardStore';
import { useKeybindStore } from '../../stores/keybindStore';
import type { User } from '@veyvox/shared';
import { SoundboardController } from './SoundboardController';
import { SoundboardButton } from './SoundboardButton';
import { receiveSoundboardPlay, stopSoundboardPlayback } from '../../audio/soundboardPlayback';

const api = vi.hoisted(() => ({ list: vi.fn(), play: vi.fn(), update: vi.fn(), remove: vi.fn() }));
vi.mock('../../api/client', async importOriginal => ({
  ...await importOriginal<typeof import('../../api/client')>(), api: { soundboard: api },
}));
vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
vi.mock('../../audio/soundboardPlayback', () => ({ receiveSoundboardPlay: vi.fn(), stopSoundboardPlayback: vi.fn(), updateSoundboardVolume: vi.fn() }));
const clip = { id: '1', spaceId: 'space', uploaderId: 'me', name: 'Victory', emoji: '🔊', filename: '1.wav', durationSeconds: 1, createdAt: 1 };

beforeEach(() => {
  vi.clearAllMocks(); useSoundboardStore.getState().reset();
  useAuthStore.setState({ user: { id: 'me' } as User });
  useSpaceStore.setState({ spacePermissions: new Map([['space', permissionsToString(PermissionBits.ATTACH_FILES)]]),
    channelPermissions: new Map([['voice', permissionsToString(PermissionBits.SPEAK | PermissionBits.CONNECT | PermissionBits.VIEW_CHANNEL)]]),
    spaceChannelIndex: new Map([['voice', { spaceId: 'space', type: 'voice' }]]),
    channelToSpaceMap: new Map([['voice', 'space']]) });
  useVoiceStore.setState({ ...useVoiceStore.getInitialState(), currentVoiceChannelId: 'voice', isLiveKitConnected: true, voiceConnectionStatus: 'connected' });
  useSoundboardPreferences.setState({ shortcuts: {}, favorites: {} }); useKeybindStore.setState({ keybinds: [] });
  api.list.mockResolvedValue({ settings: DEFAULT_SOUNDBOARD_SETTINGS, sounds: [clip] });
  api.play.mockResolvedValue({ success: true }); api.remove.mockResolvedValue({ success: true });
});

const renderLibrary = () => render(<SoundboardLibrary spaceId="space" channelId="voice" />);
describe('soundboard library UX and gating', () => {
  it('plays through the current API and searches without mutating the catalog', async () => {
    renderLibrary(); fireEvent.click(await screen.findByRole('button', { name: 'Play Victory' }));
    await waitFor(() => expect(api.play).toHaveBeenCalledWith('space', '1', 'voice'));
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'missing' } });
    expect(screen.getByText('No sounds match your search.')).toBeInTheDocument();
  });
  it('routes a shortcut and button through the same in-flight playback lock', async () => {
    let finish!: () => void;
    api.play.mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve; }));
    const prefix = `${soundboardKey('space')}:`;
    useSoundboardPreferences.getState().setShortcut(prefix + clip.id,
      { code: 'F13', ctrl: false, alt: false, shift: false, meta: false, label: 'F13' });
    render(<><SoundboardController /><SoundboardLibrary spaceId="space" channelId="voice" /></>);
    const button = await screen.findByRole('button', { name: 'Play Victory' });
    fireEvent.click(button);
    fireEvent.keyDown(document.body, { key: 'F13', code: 'F13' });
    expect(api.play).toHaveBeenCalledOnce();
    expect(button).toBeDisabled();
    await act(async () => { finish(); });
    expect(button).toBeDisabled();
  });
  it('blocks permission-muted or disconnected playback before making a doomed request', async () => {
    useVoiceStore.setState({ permissionMutedUserIds: new Set(['space:me']) });
    renderLibrary();
    const button = await screen.findByRole('button', { name: 'Play Victory' });
    expect(button).toBeDisabled();
    act(() => { useVoiceStore.setState({ permissionMutedUserIds: new Set(), isLiveKitConnected: false }); });
    expect(button).toBeDisabled();
    expect(api.play).not.toHaveBeenCalled();
  });
  it('blocks playback for server mute and clips exceeding a lowered cap', async () => {
    useVoiceStore.setState({ spaceMutedUserIds: new Set(['space:me']) });
    api.list.mockResolvedValue({ settings: { ...DEFAULT_SOUNDBOARD_SETTINGS, maxDurationSeconds: 0.5 }, sounds: [clip] });
    renderLibrary(); expect(await screen.findByRole('button', { name: 'Play Victory' })).toBeDisabled();
    expect(screen.getByText('Exceeds the current duration limit')).toBeInTheDocument();
  });
  it('does not expose uploads when member uploads are disabled', async () => {
    api.list.mockResolvedValue({ settings: { ...DEFAULT_SOUNDBOARD_SETTINGS, allowMemberUploads: false }, sounds: [clip] });
    renderLibrary(); await screen.findByRole('button', { name: 'Play Victory' });
    expect(screen.queryByRole('button', { name: 'Add sound' })).not.toBeInTheDocument();
  });
  it('allows the native uploader to confirm deletion', async () => {
    renderLibrary(); fireEvent.click(await screen.findByRole('button', { name: 'Delete Victory' }));
    useSoundboardPreferences.getState().toggleFavorite(`${soundboardKey('space')}:1`);
    expect(api.remove).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(api.remove).toHaveBeenCalledWith('space', '1'));
    // The id is never used again, so its star would stay on this device forever.
    await waitFor(() => expect(useSoundboardPreferences.getState().favorites).toEqual({}));
  });
  it('renames a sound, and keeps the form open when the server refuses', async () => {
    renderLibrary(); fireEvent.click(await screen.findByRole('button', { name: 'Edit Victory' }));
    const field = screen.getByRole('textbox', { name: 'Name' });
    expect(field).toHaveFocus();
    fireEvent.change(field, { target: { value: '  ' } });
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    fireEvent.change(field, { target: { value: ' Tada ' } });
    api.update.mockRejectedValueOnce(new Error('refused'));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(field).toHaveValue(' Tada ');
    api.update.mockResolvedValueOnce({ ...clip, name: 'Tada' });
    api.list.mockResolvedValue({ settings: DEFAULT_SOUNDBOARD_SETTINGS, sounds: [{ ...clip, name: 'Tada' }] });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('button', { name: 'Edit Tada' })).toHaveFocus();
    expect(api.update).toHaveBeenLastCalledWith('space', '1', { name: 'Tada', emoji: '🔊' });
  });
  it('cancels an edit with Escape without closing the dialog or calling the API', async () => {
    render(<SoundboardController />);
    act(() => useSoundboardStore.getState().setOpen(true));
    fireEvent.click(await screen.findByRole('button', { name: 'Edit Victory' }));
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Name' }), { key: 'Escape' });
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Play Victory' })).toBeInTheDocument();
    expect(api.update).not.toHaveBeenCalled();
  });
  it('offers no changes to a sound of someone else without Manage Space', async () => {
    api.list.mockResolvedValue({ settings: DEFAULT_SOUNDBOARD_SETTINGS, sounds: [{ ...clip, uploaderId: 'other' }] });
    renderLibrary(); await screen.findByRole('button', { name: 'Play Victory' });
    expect(screen.queryByRole('button', { name: 'Edit Victory' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Delete Victory' })).not.toBeInTheDocument();
  });
  it('captures and clears an individual personal shortcut', async () => {
    renderLibrary(); const input = await screen.findByRole('textbox', { name: 'Shortcut for Victory' });
    fireEvent.focus(input); fireEvent.keyDown(input, { key: 'k', code: 'KeyK', ctrlKey: true });
    expect(useSoundboardPreferences.getState().shortcuts[`${soundboardKey('space')}:1`]?.label).toBe('Ctrl + K');
    fireEvent.click(screen.getByRole('button', { name: 'Clear shortcut' }));
    expect(useSoundboardPreferences.getState().shortcuts).toEqual({});
  });
  it('allows reusing a shortcut after another client deletes its sound', async () => {
    const removed = { ...clip, id: '2', name: 'Removed' };
    const prefix = `${soundboardKey('space')}:`;
    const shortcut = { code: 'F13', ctrl: false, alt: false, shift: false, meta: false, label: 'F13' };
    useSoundboardPreferences.getState().setShortcut(prefix + removed.id, shortcut);
    api.list.mockResolvedValue({ settings: DEFAULT_SOUNDBOARD_SETTINGS, sounds: [clip, removed] });
    renderLibrary();
    const input = await screen.findByRole('textbox', { name: 'Shortcut for Victory' });
    fireEvent.focus(input); fireEvent.keyDown(input, { key: 'F13', code: 'F13' });
    expect(useSoundboardPreferences.getState().shortcuts[prefix + clip.id]).toBeUndefined();
    expect(screen.getByRole('alert')).toBeInTheDocument();

    // The websocket refresh updates the catalog, but does not remove this device's preferences.
    api.list.mockResolvedValue({ settings: DEFAULT_SOUNDBOARD_SETTINGS, sounds: [clip] });
    await act(async () => { await useSoundboardStore.getState().load('space'); });
    expect(screen.queryByRole('textbox', { name: 'Shortcut for Removed' })).not.toBeInTheDocument();
    expect(useSoundboardPreferences.getState().shortcuts[prefix + removed.id]).toEqual(shortcut);
    fireEvent.focus(input); fireEvent.keyDown(input, { key: 'F13', code: 'F13' });
    expect(useSoundboardPreferences.getState().shortcuts[prefix + clip.id]).toEqual(shortcut);
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});

describe('soundboard favorites and preview', () => {
  it('filters by favorite and keeps the star on this device', async () => {
    api.list.mockResolvedValue({ settings: DEFAULT_SOUNDBOARD_SETTINGS, sounds: [clip, { ...clip, id: '2', name: 'Defeat' }] });
    renderLibrary(); fireEvent.click(await screen.findByRole('button', { name: 'Add Defeat to favorites' }));
    fireEvent.click(screen.getByRole('button', { name: 'Favorites' }));
    expect(screen.getByRole('button', { name: 'Play Defeat' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Play Victory' })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Remove Defeat from favorites' }));
    expect(screen.getByText(/No favorites yet/)).toBeInTheDocument();
  });
  it('previews without the API and stops the clip that is playing', async () => {
    renderLibrary(); fireEvent.click(await screen.findByRole('button', { name: 'Preview Victory' }));
    expect(receiveSoundboardPlay).toHaveBeenCalledWith('voice', 'space', clip);
    act(() => { useSoundboardStore.setState({ playingId: '1' }); });
    fireEvent.click(within(screen.getByRole('button', { name: 'Play Victory' }).parentElement!).getByRole('button', { name: 'Stop' }));
    expect(stopSoundboardPlayback).toHaveBeenCalledOnce();
    expect(api.play).not.toHaveBeenCalled();
  });
});

describe('compact soundboard', () => {
  const many = Array.from({ length: 12 }, (_, i) => ({ ...clip, id: String(i + 1), name: `Sound ${i + 1}` }));
  const openQuick = async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Soundboard' }));
    return screen.findByRole('dialog', { name: 'Soundboard' });
  };
  it('plays from the button without opening the full panel', async () => {
    render(<SoundboardButton />); const panel = await openQuick();
    fireEvent.click(await within(panel).findByRole('button', { name: 'Play Victory' }));
    await waitFor(() => expect(api.play).toHaveBeenCalledWith('space', '1', 'voice'));
    expect(useSoundboardStore.getState().open).toBe(false);
    expect(within(panel).queryByRole('button', { name: 'Add sound' })).not.toBeInTheDocument();
  });
  it('lists favorites first and offers a search only when there is something to look through', async () => {
    render(<SoundboardButton />); let panel = await openQuick();
    await within(panel).findByRole('button', { name: 'Play Victory' });
    expect(within(panel).queryByRole('searchbox')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Soundboard' }));
    act(() => useSoundboardStore.getState().reset());
    api.list.mockResolvedValue({ settings: DEFAULT_SOUNDBOARD_SETTINGS, sounds: many });
    useSoundboardPreferences.getState().toggleFavorite(`${soundboardKey('space')}:9`);
    panel = await openQuick();
    await within(panel).findByRole('button', { name: 'Play Sound 9' });
    expect(within(panel).getAllByRole('button', { name: /^Play/ })[0]).toHaveAccessibleName('Play Sound 9');
    expect(within(panel).getByRole('searchbox')).toHaveFocus();
    fireEvent.change(within(panel).getByRole('searchbox'), { target: { value: 'sound 12' } });
    expect(within(panel).getAllByRole('button', { name: /^Play/ })).toHaveLength(1);
  });
  it('hands over to the full panel, which gives focus back to the button', async () => {
    render(<><SoundboardController /><SoundboardButton /></>);
    const panel = await openQuick();
    fireEvent.click(within(panel).getByRole('button', { name: 'Open the full soundboard' }));
    expect(panel).not.toBeInTheDocument();
    expect(await screen.findByRole('button', { name: 'Add sound' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.getByRole('button', { name: 'Soundboard' })).toHaveFocus();
  });
  it('closes on Escape without passing it on, and when the call drops', async () => {
    const outer = vi.fn(); window.addEventListener('keydown', outer);
    render(<SoundboardButton />); const panel = await openQuick();
    fireEvent.keyDown(panel, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(outer).not.toHaveBeenCalled();
    window.removeEventListener('keydown', outer);
    await openQuick();
    act(() => { useVoiceStore.setState({ isLiveKitConnected: false }); });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    act(() => { useVoiceStore.setState({ isLiveKitConnected: true }); });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });
});
