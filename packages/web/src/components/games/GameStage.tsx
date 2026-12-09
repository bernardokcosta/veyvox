import { useEffect, useLayoutEffect, useRef } from 'react';
import { layoutRect } from '../../platform/interfaceScale';
import { useGameStore } from '../../stores/gameStore';
import { useGameStageAnchor } from './gameStageAnchor';

/**
 * Focused full-bleed game stage rendered inside `VoiceGrid` (desktop and mobile `voice-full`).
 *
 * Acquires a `presentView` lease while mounted so background music plays only when
 * visibly focused, and publishes the iframe slot's `layoutRect` so `GameSession`'s
 * single persistent `<GameIframeHost>` overlays this exact region without reloading.
 * Minimize and leave controls are owned by the game UI itself via `VeyvoxGameBridge`.
 */
export function GameStage() {
  const joinedRoom = useGameStore((s) => s.joinedRoom);
  const slotRef = useRef<HTMLDivElement | null>(null);

  // Lease a presented-view token so GameIframeHost enables focused audio/music.
  useEffect(() => {
    const token = Symbol('game-stage');
    useGameStore.getState().presentView(token);
    return () => {
      useGameStore.getState().unpresentView(token);
    };
  }, []);

  // Measure the slot container and report its layout rect to GameSession.
  useLayoutEffect(() => {
    const el = slotRef.current;
    if (!el) return;

    const update = () => {
      const r = layoutRect(el.getBoundingClientRect());
      useGameStageAnchor.getState().setStageSlot(true, {
        top: r.top,
        left: r.left,
        width: r.width,
        height: r.height,
      });
    };

    update();
    const ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(update) : null;
    ro?.observe(el);
    window.addEventListener('resize', update);
    window.addEventListener('scroll', update, true);

    return () => {
      ro?.disconnect();
      window.removeEventListener('resize', update);
      window.removeEventListener('scroll', update, true);
      useGameStageAnchor.getState().setStageSlot(false, null);
    };
  }, []);

  if (!joinedRoom) return null;

  return (
    <div
      data-testid="game-stage"
      className="flex-1 min-h-0 w-full h-full flex flex-col rounded-xl overflow-hidden bg-surface-base"
    >
      <div
        ref={slotRef}
        data-testid="game-stage-slot"
        className="flex-1 min-h-0 w-full relative bg-surface-base"
      />
    </div>
  );
}
