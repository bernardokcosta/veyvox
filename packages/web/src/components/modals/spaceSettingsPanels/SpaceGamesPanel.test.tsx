import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { SpaceGameInfo } from '@veyvox/shared/src/games';

vi.mock('../../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

import { api } from '../../../api/client';
import { useAuthStore } from '../../../stores/authStore';
import { SpaceGamesPanel } from './SpaceGamesPanel';

function makeSpaceGame(over: Partial<SpaceGameInfo> = {}): SpaceGameInfo {
  return {
    id: 'juno',
    name: 'Juno',
    version: '1.0.0',
    description: 'Fast-paced card game for voice channels.',
    author: 'Veyvox',
    minPlayers: 2,
    maxPlayers: 10,
    capabilities: { ranking: true, bots: true },
    enabled: true,
    enabledByDefault: true,
    status: 'installed',
    iconUrl: '/api/games/juno/icon',
    coverUrl: '/api/games/juno/cover',
    ...over,
  };
}

beforeEach(() => {
  vi.restoreAllMocks();
  useAuthStore.setState({ sessionRevision: 1 });
});

afterEach(() => {
  cleanup();
});

describe('SpaceGamesPanel', () => {
  it('lists instance games with description, player range, and no manifest URL input', async () => {
    const juno = makeSpaceGame();
    const chess = makeSpaceGame({
      id: 'chess',
      name: 'Chess',
      version: '2.0.0',
      description: 'Classic board game.',
      minPlayers: 2,
      maxPlayers: 2,
      enabled: false,
      iconUrl: '/api/games/chess/icon',
      coverUrl: '/api/games/chess/cover',
    });
    const listSpy = vi.spyOn(api.spaceGames, 'list').mockResolvedValue({ games: [juno, chess] });

    render(<SpaceGamesPanel spaceId="space-1" />);

    expect(await screen.findByText('Juno')).toBeInTheDocument();
    expect(listSpy).toHaveBeenCalledWith('space-1');
    expect(screen.getByText('Fast-paced card game for voice channels.')).toBeInTheDocument();
    expect(screen.getByText('2–10 players')).toBeInTheDocument();
    expect(screen.getByText('Chess')).toBeInTheDocument();
    expect(screen.getByText('Classic board game.')).toBeInTheDocument();
    expect(screen.getByText('2–2 players')).toBeInTheDocument();

    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
    expect(screen.queryByLabelText(/manifest/i)).not.toBeInTheDocument();
  });

  it('toggles a game enabled/disabled in this space', async () => {
    const user = userEvent.setup();
    const juno = makeSpaceGame({ enabled: true });
    vi.spyOn(api.spaceGames, 'list').mockResolvedValue({ games: [juno] });
    const setEnabledSpy = vi
      .spyOn(api.spaceGames, 'setEnabled')
      .mockResolvedValue({ game: makeSpaceGame({ enabled: false }) });

    render(<SpaceGamesPanel spaceId="space-1" />);

    const toggle = await screen.findByRole('switch', { name: 'Enable Juno in this space' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');

    await user.click(toggle);

    await waitFor(() => {
      expect(setEnabledSpy).toHaveBeenCalledWith('space-1', 'juno', false);
    });
    expect(toggle).toHaveAttribute('aria-checked', 'false');
  });

  it('shows an empty state when the instance has no games installed', async () => {
    vi.spyOn(api.spaceGames, 'list').mockResolvedValue({ games: [] });

    render(<SpaceGamesPanel spaceId="space-1" />);

    expect(await screen.findByText('No games are installed on this instance yet.')).toBeInTheDocument();
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
  });
});
