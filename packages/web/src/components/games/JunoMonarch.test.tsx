import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { I18nextProvider } from 'react-i18next';
import i18n from '../../i18n';
import { useJunoStore } from '../../stores/junoStore';
import { JunoMatch } from './JunoMatch';
import { junoGame } from './junoTestFixtures';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

afterEach(() => {
  useJunoStore.getState().reset();
  vi.restoreAllMocks();
});

describe('Juno Monarca swap UI', () => {
  it('opens the royal target picker when playing Monarca with remaining cards and submits targetUserId', () => {
    const command = vi.fn().mockResolvedValue(undefined);
    const game = junoGame('playing');
    game.monarchEnabled = true;
    game.currentPlayerId = 'a';
    game.players = [
      { userId: 'a', name: 'Alice', cardCount: 2, announced: false },
      { userId: 'b', name: 'Bob', cardCount: 1, announced: false },
      { userId: 'c', name: 'Carol', cardCount: 5, announced: false },
    ];
    game.hand = [
      { id: 'm1', color: null, face: 'monarch' },
      { id: 'c1', color: 'coral', face: '5' },
    ];
    useJunoStore.setState({
      target: { origin: window.location.origin, channelId: 'voice', userId: 'a' },
      connected: true,
      supported: true,
      snapshot: { revision: 3, game, supportsMonarch: true },
      observedAt: Date.now(),
      command,
    });

    render(<I18nextProvider i18n={i18n}><JunoMatch /></I18nextProvider>);

    fireEvent.click(screen.getByRole('button', { name: /Monarch/i }));
    expect(screen.getByRole('group', { name: /Royal Decree/i })).toBeInTheDocument();
    expect(command).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: /Swap hands with Bob/i }));
    expect(command).toHaveBeenCalledWith({
      type: 'play',
      cardId: 'm1',
      targetUserId: 'b',
      announce: false,
    });
  });

  it('plays Monarca immediately without opening the picker when it is the last card', () => {
    const command = vi.fn().mockResolvedValue(undefined);
    const game = junoGame('playing');
    game.monarchEnabled = true;
    game.currentPlayerId = 'a';
    game.hand = [{ id: 'm-last', color: null, face: 'monarch' }];
    useJunoStore.setState({
      target: { origin: window.location.origin, channelId: 'voice', userId: 'a' },
      connected: true,
      supported: true,
      snapshot: { revision: 4, game, supportsMonarch: true },
      observedAt: Date.now(),
      command,
    });

    render(<I18nextProvider i18n={i18n}><JunoMatch /></I18nextProvider>);

    fireEvent.click(screen.getByRole('button', { name: /Monarch/i }));
    expect(command).toHaveBeenCalledWith({ type: 'play', cardId: 'm-last', announce: false });
  });

  it('displays the royal swap banner on a newly confirmed Monarca move', () => {
    const game = junoGame('playing');
    game.monarchEnabled = true;
    game.currentPlayerId = 'a';
    game.players = [
      { userId: 'a', name: 'Alice', cardCount: 3, announced: false },
      { userId: 'b', name: 'Bob', cardCount: 2, announced: false },
    ];
    game.lastMove = { id: 'move-1', type: 'start', userId: 'a' };
    useJunoStore.setState({
      target: { origin: window.location.origin, channelId: 'voice', userId: 'a' },
      connected: true,
      supported: true,
      snapshot: { revision: 1, game, supportsMonarch: true },
      observedAt: Date.now(),
    });

    const { rerender } = render(<I18nextProvider i18n={i18n}><JunoMatch /></I18nextProvider>);
    expect(screen.queryByText(/The Monarchy Begins!/i)).not.toBeInTheDocument();

    act(() => {
      useJunoStore.setState({
        snapshot: {
          revision: 2,
          supportsMonarch: true,
          game: {
            ...game,
            lastMove: {
              id: 'move-2',
              type: 'play',
              userId: 'a',
              targetUserId: 'b',
              card: { id: 'm1', color: null, face: 'monarch' },
            },
          },
        },
      });
    });
    rerender(<I18nextProvider i18n={i18n}><JunoMatch /></I18nextProvider>);
    expect(screen.getByText(/The Monarchy Begins!/i)).toBeInTheDocument();
  });
});
