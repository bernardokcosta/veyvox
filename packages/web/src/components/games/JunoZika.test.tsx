// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { I18nextProvider } from 'react-i18next';
import type { JunoView } from '@veyvox/shared/src/juno';
import i18n from '../../i18n';
import { useJunoStore } from '../../stores/junoStore';
import { JunoMatch } from './JunoMatch';
import { JunoZikaEffects } from './JunoZikaEffects';
import { junoGame } from './junoTestFixtures';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

afterEach(() => {
  cleanup();
  useJunoStore.getState().reset();
});

function setupMatch(overrides: Partial<JunoView> = {}) {
  const command = vi.fn().mockResolvedValue(undefined);
  const game: JunoView = {
    ...junoGame('playing'),
    zikaEnabled: true,
    currentPlayerId: 'a',
    hand: [
      { id: 'zika-1', color: null, face: 'zika' },
      { id: 'n1', color: 'coral', face: '5' },
    ],
    ...overrides,
  };
  useJunoStore.setState({
    target: { origin: 'https://host.test', channelId: 'voice', userId: 'a' },
    connected: true,
    pending: false,
    stale: false,
    error: null,
    observedAt: Date.now(),
    snapshot: { revision: 3, game, supportsMemory: true, supportsIntoxicated: true, supportsPizza: true, supportsMonarch: true, supportsZika: true },
    command,
  });
  return { command, game };
}

describe('Juno Zika UI & swap effects', () => {
  it('plays Zika immediately on click without opening a color picker', () => {
    const { command } = setupMatch();
    render(<I18nextProvider i18n={i18n}><JunoMatch /></I18nextProvider>);
    fireEvent.click(screen.getByRole('button', { name: /Zika/i }));
    expect(command).toHaveBeenCalledWith({ type: 'play', cardId: 'zika-1', announce: false });
  });

  it('shows the table banner and private 3D swap showcase for the Zika victim and highlights new cards', () => {
    const onZikaHighlight = vi.fn();
    const base = junoGame('playing');
    const { rerender } = render(
      <I18nextProvider i18n={i18n}>
        <JunoZikaEffects
          move={{ id: 'prev', type: 'start', userId: 'a' }}
          players={base.players}
          viewerId="b"
          active
          playerName={p => p?.name ?? ''}
          onZikaHighlight={onZikaHighlight}
        />
      </I18nextProvider>,
    );

    rerender(
      <I18nextProvider i18n={i18n}>
        <JunoZikaEffects
          move={{
            id: 'zika-move-1',
            type: 'play',
            userId: 'a',
            targetUserId: 'b',
            amount: 2,
            card: { id: 'zika-1', color: null, face: 'zika' },
            zikaSwap: {
              removed: [
                { id: 'r1', color: null, face: 'wild' },
                { id: 'r2', color: 'coral', face: 'draw2' },
              ],
              added: [
                { id: 'a1', color: 'mint', face: '4' },
                { id: 'a2', color: 'sky', face: '8' },
              ],
            },
          }}
          players={base.players}
          viewerId="b"
          active
          playerName={p => p?.name ?? ''}
          onZikaHighlight={onZikaHighlight}
        />
      </I18nextProvider>,
    );

    expect(screen.getByText(/ZIKA!/i)).toBeTruthy();
    expect(screen.getByText(new RegExp(base.players.find(p => p.userId === 'b')!.name))).toBeTruthy();
    expect(onZikaHighlight).toHaveBeenCalledWith(['a1', 'a2']);
    expect(document.querySelectorAll('.juno-zika-flip-slot')).toHaveLength(2);
  });

  it('shows the escaped banner and no showcase when the victim already held only normal cards', () => {
    const onZikaHighlight = vi.fn();
    const base = junoGame('playing');
    const { rerender } = render(
      <I18nextProvider i18n={i18n}>
        <JunoZikaEffects
          move={{ id: 'prev', type: 'start', userId: 'a' }}
          players={base.players}
          viewerId="b"
          active
          playerName={p => p?.name ?? ''}
          onZikaHighlight={onZikaHighlight}
        />
      </I18nextProvider>,
    );

    rerender(
      <I18nextProvider i18n={i18n}>
        <JunoZikaEffects
          move={{
            id: 'zika-move-0',
            type: 'play',
            userId: 'a',
            targetUserId: 'b',
            amount: 0,
            card: { id: 'zika-1', color: null, face: 'zika' },
            zikaSwap: { removed: [], added: [] },
          }}
          players={base.players}
          viewerId="b"
          active
          playerName={p => p?.name ?? ''}
          onZikaHighlight={onZikaHighlight}
        />
      </I18nextProvider>,
    );

    expect(document.querySelector('.juno-zika-banner-escaped')).toBeTruthy();
    expect(document.querySelector('.juno-zika-showcase')).toBeNull();
    expect(onZikaHighlight).not.toHaveBeenCalled();
  });
});
