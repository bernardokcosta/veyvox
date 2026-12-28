import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { InstalledGameInfo } from '@veyvox/shared/src/games';

vi.mock('../../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

import { api } from '../../../api/client';
import { useAuthStore } from '../../../stores/authStore';
import { useUIStore } from '../../../stores/uiStore';
import { GamesPanel } from './GamesPanel';

function makeGame(over: Partial<InstalledGameInfo> = {}): InstalledGameInfo {
  return {
    id: 'juno',
    manifestUrl: 'https://example.com/juno/manifest.json',
    name: 'Juno',
    version: '1.0.0',
    description: 'Fast-paced card game for voice channels.',
    author: 'Veyvox',
    license: 'AGPL-3.0-only',
    homepage: 'https://example.com/juno',
    minPlayers: 2,
    maxPlayers: 10,
    capabilities: { ranking: true, bots: true },
    autoUpdate: true,
    enabledByDefault: true,
    status: 'installed',
    lastError: null,
    installedAt: '2026-12-09T00:00:00.000Z',
    updatedAt: '2026-12-09T00:00:00.000Z',
    lastCheckedAt: '2026-12-09T00:00:00.000Z',
    hasIcon: true,
    hasCover: true,
    disabled: false,
    previousVersion: null,
    permissions: ['voice.presence', 'profiles.read'],
    optionalPermissions: [],
    pendingUpdate: null,
    ...over,
  };
}

beforeEach(() => {
  vi.restoreAllMocks();
  useAuthStore.setState({ sessionRevision: 1 });
  useUIStore.setState({ toasts: [] });
});

afterEach(() => {
  cleanup();
});

describe('GamesPanel', () => {
  it('lists installed games with metadata, status pill, and error details', async () => {
    const juno = makeGame();
    const broken = makeGame({
      id: 'chess',
      name: 'Chess',
      version: '0.2.0',
      author: 'Community',
      manifestUrl: 'https://example.com/chess/manifest.json',
      status: 'error',
      lastError: 'SHA-256 mismatch',
      autoUpdate: false,
      enabledByDefault: false,
      hasIcon: false,
    });
    vi.spyOn(api.adminGames, 'list').mockResolvedValue({ games: [juno, broken] });

    render(<GamesPanel />);

    expect(await screen.findByText('Juno')).toBeInTheDocument();
    expect(screen.getByText('v1.0.0')).toBeInTheDocument();
    expect(screen.getByText('https://example.com/juno/manifest.json')).toBeInTheDocument();
    expect(screen.getByText('Installed')).toBeInTheDocument();

    expect(screen.getByText('Chess')).toBeInTheDocument();
    expect(screen.getByText('v0.2.0')).toBeInTheDocument();
    expect(screen.getByText('Error')).toBeInTheDocument();
    expect(screen.getByText('SHA-256 mismatch')).toBeInTheDocument();
    expect(screen.getByText(/execute code on this server/i)).toBeInTheDocument();
  });

  it('shows an empty state when no games are installed', async () => {
    vi.spyOn(api.adminGames, 'list').mockResolvedValue({ games: [] });

    render(<GamesPanel />);

    expect(await screen.findByText('No games installed yet.')).toBeInTheDocument();
  });

  it('shows what a game asks for and installs exactly that after confirmation', async () => {
    const user = userEvent.setup();
    vi.spyOn(api.adminGames, 'list').mockResolvedValue({ games: [] });
    const installed = makeGame({
      id: 'poker',
      name: 'Poker',
      version: '1.2.3',
      manifestUrl: 'https://games.example.com/poker/manifest.json',
    });
    const previewSpy = vi.spyOn(api.adminGames, 'preview').mockResolvedValue({
      preview: {
        id: 'poker',
        name: 'Poker',
        version: '1.2.3',
        description: 'Cards.',
        author: 'Casino',
        permissions: ['ranking.write'],
        optionalPermissions: [],
        signed: false,
        manifestHash: 'abc',
      },
    });
    const installSpy = vi.spyOn(api.adminGames, 'install').mockResolvedValue({ game: installed });

    render(<GamesPanel />);
    await screen.findByText('No games installed yet.');

    const input = screen.getByLabelText('Manifest URL');
    await user.type(input, 'https://games.example.com/poker/manifest.json');
    await user.click(screen.getByRole('button', { name: 'Install game' }));

    expect(await screen.findByText('Install Poker v1.2.3?')).toBeInTheDocument();
    expect(previewSpy).toHaveBeenCalledWith('https://games.example.com/poker/manifest.json');
    expect(screen.getByText('Record results and award XP')).toBeInTheDocument();
    expect(screen.queryByText('Read member names and avatars')).not.toBeInTheDocument();
    expect(screen.getByText(/not signed/)).toBeInTheDocument();
    expect(installSpy).not.toHaveBeenCalled();
    await user.click(screen.getAllByRole('button', { name: 'Install game' }).at(-1)!);

    await waitFor(() => {
      expect(installSpy).toHaveBeenCalledWith('https://games.example.com/poker/manifest.json', 'abc', {});
    });
    expect(await screen.findByText('Poker')).toBeInTheDocument();
    expect(screen.getByText('v1.2.3')).toBeInTheDocument();
    expect(input).toHaveValue('');
  });

  it('connects players directly only if an admin says so, at the installation or later', async () => {
    const user = userEvent.setup();
    const direct = (allowed: boolean, undecided: boolean) =>
      [{ permission: 'realtime.direct' as const, allowed, undecided }];
    vi.spyOn(api.adminGames, 'list').mockResolvedValue({ games: [makeGame({ optionalPermissions: direct(false, true) })] });
    vi.spyOn(api.adminGames, 'preview').mockResolvedValue({
      preview: {
        id: 'shooter', name: 'Shooter', version: '1.0.0', description: '', author: 'Arcade',
        permissions: ['realtime.data'], optionalPermissions: ['realtime.direct'], signed: false, manifestHash: 'abc',
      },
    });
    const install = vi.spyOn(api.adminGames, 'install').mockResolvedValue({ game: makeGame({ id: 'shooter', name: 'Shooter' }) });
    const update = vi.spyOn(api.adminGames, 'updateSettings')
      .mockResolvedValue({ game: makeGame({ optionalPermissions: direct(true, false) }) });
    render(<GamesPanel />);

    expect(await screen.findByText(/stays off until you turn it on/)).toBeInTheDocument();
    await user.click(screen.getByRole('switch', { name: 'Connect players of Juno directly' }));
    await waitFor(() => expect(update).toHaveBeenCalledWith('juno', { optionalPermissions: { 'realtime.direct': true } }));
    expect(screen.queryByText(/stays off until you turn it on/)).not.toBeInTheDocument();

    await user.type(screen.getByLabelText('Manifest URL'), 'https://example.com/shooter/manifest.json');
    await user.click(screen.getByRole('button', { name: 'Install game' }));
    const choice = await screen.findByRole('switch', { name: 'Connect players of Shooter directly' });
    expect(choice).toHaveAttribute('aria-checked', 'false');
    expect(screen.getAllByText(/each other’s IP address/)).toHaveLength(2);
    await user.click(screen.getAllByRole('button', { name: 'Install game' }).at(-1)!);
    await waitFor(() => expect(install).toHaveBeenCalledWith(expect.any(String), 'abc', { 'realtime.direct': false }));
  });

  it('triggers manual update and refreshes the game version', async () => {
    const user = userEvent.setup();
    const juno = makeGame({ version: '1.0.0' });
    const updatedJuno = makeGame({ version: '1.1.0' });
    vi.spyOn(api.adminGames, 'list').mockResolvedValue({ games: [juno] });
    const updateSpy = vi.spyOn(api.adminGames, 'update').mockResolvedValue({ game: updatedJuno });

    render(<GamesPanel />);
    await screen.findByText('Juno');

    await user.click(screen.getByRole('button', { name: 'Update' }));

    await waitFor(() => {
      expect(updateSpy).toHaveBeenCalledWith('juno', undefined);
    });
    expect(await screen.findByText('v1.1.0')).toBeInTheDocument();
  });

  it('toggles autoUpdate and enabledByDefault via updateSettings', async () => {
    const user = userEvent.setup();
    const juno = makeGame({ autoUpdate: true, enabledByDefault: false });
    vi.spyOn(api.adminGames, 'list').mockResolvedValue({ games: [juno] });
    const settingsSpy = vi
      .spyOn(api.adminGames, 'updateSettings')
      .mockResolvedValueOnce({ game: makeGame({ autoUpdate: false, enabledByDefault: false }) })
      .mockResolvedValueOnce({ game: makeGame({ autoUpdate: false, enabledByDefault: true }) });

    render(<GamesPanel />);
    await screen.findByText('Juno');

    const autoUpdateSwitch = screen.getByRole('switch', { name: 'Auto-update for Juno' });
    const defaultSwitch = screen.getByRole('switch', { name: 'Enabled by default in new spaces for Juno' });

    expect(autoUpdateSwitch).toHaveAttribute('aria-checked', 'true');
    expect(defaultSwitch).toHaveAttribute('aria-checked', 'false');

    await user.click(autoUpdateSwitch);
    await waitFor(() => {
      expect(settingsSpy).toHaveBeenNthCalledWith(1, 'juno', { autoUpdate: false });
    });
    expect(autoUpdateSwitch).toHaveAttribute('aria-checked', 'false');

    await user.click(defaultSwitch);
    await waitFor(() => {
      expect(settingsSpy).toHaveBeenNthCalledWith(2, 'juno', { enabledByDefault: true });
    });
    expect(defaultSwitch).toHaveAttribute('aria-checked', 'true');
  });

  it('asks before an update that wants more permissions', async () => {
    const user = userEvent.setup();
    const juno = makeGame({ pendingUpdate: { version: '1.1.0', permissions: ['ranking.write'] } });
    vi.spyOn(api.adminGames, 'list').mockResolvedValue({ games: [juno] });
    const updateSpy = vi.spyOn(api.adminGames, 'update').mockResolvedValue({ game: makeGame({ version: '1.1.0' }) });

    render(<GamesPanel />);
    expect(await screen.findByText('Version 1.1.0 asks for more access:')).toBeInTheDocument();
    expect(screen.getByText('Record results and award XP')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Approve and update' }));

    expect(updateSpy).toHaveBeenCalledWith('juno', ['ranking.write']);
    await waitFor(() => expect(screen.queryByText(/asks for more access/)).not.toBeInTheDocument());
    expect(screen.getByText('v1.1.0')).toBeInTheDocument();
  });

  it('turns a game off for the instance and rolls back to the kept version', async () => {
    const user = userEvent.setup();
    const juno = makeGame({ version: '1.1.0', previousVersion: '1.0.0' });
    vi.spyOn(api.adminGames, 'list').mockResolvedValue({ games: [juno] });
    const settingsSpy = vi
      .spyOn(api.adminGames, 'updateSettings')
      .mockResolvedValue({ game: { ...juno, disabled: true } });
    const rollbackSpy = vi
      .spyOn(api.adminGames, 'rollback')
      .mockResolvedValue({ game: makeGame({ autoUpdate: false }) });

    render(<GamesPanel />);
    await user.click(await screen.findByRole('switch', { name: 'Juno available on this instance' }));
    expect(settingsSpy).toHaveBeenCalledWith('juno', { disabled: true });
    expect(await screen.findByText('Off')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Roll back to v1.0.0' }));
    expect(rollbackSpy).toHaveBeenCalledWith('juno');
    expect(await screen.findByText('v1.0.0')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /roll back/i })).not.toBeInTheDocument();
  });

  it('requires confirmation before removing a game', async () => {
    const user = userEvent.setup();
    const juno = makeGame();
    vi.spyOn(api.adminGames, 'list').mockResolvedValue({ games: [juno] });
    const removeSpy = vi.spyOn(api.adminGames, 'remove').mockResolvedValue(undefined);

    render(<GamesPanel />);
    await screen.findByText('Juno');

    await user.click(screen.getByRole('button', { name: 'Remove' }));
    expect(removeSpy).not.toHaveBeenCalled();
    expect(screen.getByText('Remove Juno?')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Remove game' }));
    await waitFor(() => {
      expect(removeSpy).toHaveBeenCalledWith('juno');
    });
    await waitFor(() => {
      expect(screen.queryByText('Juno')).not.toBeInTheDocument();
    });
  });
});
