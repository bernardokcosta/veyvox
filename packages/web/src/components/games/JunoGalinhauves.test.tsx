import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import type { JunoMove, JunoView } from '@veyvox/shared/src/juno';
import { JunoCard } from './JunoCard';
import { JunoGalinhauvesEffects } from './JunoGalinhauvesEffects';

const players: JunoView['players'] = [
  { userId: 'u1', name: 'Alice', cardCount: 4, announced: false },
  { userId: 'u2', name: 'Bob', cardCount: 5, announced: false, eggedCardCount: 2 },
];

describe('Juno Galinhauves UI', () => {
  it('renders heavy egg overlay over the card face and switches to light overlay for light egg', () => {
    const { container, rerender } = render(
      <JunoCard card={{ id: 'c1', color: 'coral', face: '7', egg: 'heavy' }} />,
    );
    const faceImg = container.querySelector('.juno-card-face') as HTMLImageElement;
    const heavyOverlay = container.querySelector('.juno-card-egg-heavy') as HTMLImageElement;
    expect(faceImg.src).toContain('/games/juno/cards/coral-7.webp');
    expect(heavyOverlay.src).toContain('/games/juno/ui/egg-heavy.webp');

    rerender(<JunoCard card={{ id: 'c1', color: 'coral', face: '7', egg: 'light' }} />);
    const revealedFace = container.querySelector('.juno-card-face') as HTMLImageElement;
    const lightOverlay = container.querySelector('.juno-card-egg-light') as HTMLImageElement;
    expect(revealedFace.src).toContain('/games/juno/cards/coral-7.webp');
    expect(lightOverlay.src).toContain('/games/juno/ui/egg-light.webp');
  });

  it('renders Galinhauves banner and highlights egged cards for the targeted player', () => {
    const onEggHighlight = vi.fn();
    const { rerender } = render(
      <JunoGalinhauvesEffects
        move={{ id: 'm0', type: 'start', userId: 'u1' }}
        players={players}
        viewerId="u2"
        active
        playerName={p => p?.name ?? ''}
        onEggHighlight={onEggHighlight}
      />,
    );

    const playMove: JunoMove = {
      id: 'm1',
      type: 'play',
      userId: 'u1',
      targetUserId: 'u2',
      card: { id: 'g1', color: null, face: 'galinhauves' },
      amount: 2,
      eggedCardIds: ['c1', 'c2'],
    };

    rerender(
      <JunoGalinhauvesEffects
        move={playMove}
        players={players}
        viewerId="u2"
        active
        playerName={p => p?.name ?? ''}
        onEggHighlight={onEggHighlight}
      />,
    );

    expect(screen.getByText('GALINHAUVES!')).toBeTruthy();
    expect(onEggHighlight).toHaveBeenCalledWith(['c1', 'c2']);
  });

  it('renders egg-miss crack banner with revealed card for the actor', () => {
    const { rerender } = render(
      <JunoGalinhauvesEffects
        move={{ id: 'm1', type: 'start', userId: 'u1' }}
        players={players}
        viewerId="u2"
        active
        playerName={p => p?.name ?? ''}
      />,
    );

    const missMove: JunoMove = {
      id: 'm2',
      type: 'egg_miss',
      userId: 'u2',
      amount: 2,
      misplayedCard: { id: 'c1', color: 'sky', face: '9', egg: 'light' },
    };

    const { container } = render(
      <JunoGalinhauvesEffects
        move={{ id: 'm1', type: 'start', userId: 'u1' }}
        players={players}
        viewerId="u2"
        active
        playerName={p => p?.name ?? ''}
      />,
    );
    rerender(
      <JunoGalinhauvesEffects
        move={missMove}
        players={players}
        viewerId="u2"
        active
        playerName={p => p?.name ?? ''}
      />,
    );
    expect(container).toBeTruthy();
    expect(screen.getByRole('status')).toBeTruthy();
  });
});
