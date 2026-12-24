import { useEffect, useState, useSyncExternalStore } from 'react';
import { create } from 'zustand';
import type { GameOrientation, GamePresentation } from '@veyvox/shared/src/games';
import { getAndroidHost, setAndroidPresentation, subscribeAndroidHost } from '../../platform/androidHost';
import { useUIStore } from '../../stores/uiStore';

const NONE: GamePresentation = { immersive: false, orientation: 'any', keepAwake: false };

interface GamePresentationState {
  /** What the game in the open room asked for. */
  requested: GamePresentation | null;
  /** The user took the call's controls back; lasts until they open the game again. */
  suspended: boolean;
  /** What is in effect. */
  applied: GamePresentation;
  request: (presentation: GamePresentation | null) => void;
  suspend: (suspended: boolean) => void;
}

export const useGamePresentationStore = create<GamePresentationState>((set) => ({
  requested: null,
  suspended: false,
  applied: NONE,
  request: (requested) => set(requested ? { requested } : { requested: null, suspended: false }),
  suspend: (suspended) => set({ suspended }),
}));

function apply(change: Partial<GamePresentation>): void {
  useGamePresentationStore.setState(({ applied }) => ({ applied: { ...applied, ...change } }));
}

/** TypeScript's DOM library leaves `lock` out, and so does Safari. */
type LockableOrientation = ScreenOrientation & { lock?: (orientation: string) => Promise<void> };

/**
 * Gives the visible game what it asked for: on a phone the whole screen, held
 * the way it wants; anywhere a screen that stays on. The Android shell does it
 * natively and a browser as far as it can, where hiding Veyvox's own bars is
 * the part that always works.
 */
export function useGamePresentation(visible: boolean): void {
  const isMobile = useUIStore((s) => s.isMobile);
  const requested = useGamePresentationStore((s) => s.requested);
  const suspended = useGamePresentationStore((s) => s.suspended);
  const shell = useSyncExternalStore(subscribeAndroidHost, () => getAndroidHost()?.presentation === true);
  const [fullscreen, setFullscreen] = useState(false);

  const immersive = visible && isMobile && !suspended && requested?.immersive === true;
  const orientation: GameOrientation = immersive ? requested.orientation : 'any';
  const keepAwake = visible && requested?.keepAwake === true;

  useEffect(() => {
    if (!visible) useGamePresentationStore.getState().suspend(false);
  }, [visible]);

  useEffect(() => {
    if (!shell) return;
    setAndroidPresentation({ immersive, orientation, keepAwake });
    apply({ orientation, keepAwake });
  }, [shell, immersive, orientation, keepAwake]);
  useEffect(() => {
    if (!shell) return;
    return () => {
      setAndroidPresentation(NONE);
      apply(NONE);
    };
  }, [shell]);

  useEffect(() => {
    if (!immersive) return;
    apply({ immersive: true });
    const root = document.documentElement;
    let ended = false;
    let entered = false;
    const onChange = () => {
      if (!entered || document.fullscreenElement) return;
      // The user left fullscreen, so they want what it covers.
      entered = false;
      useGamePresentationStore.getState().suspend(true);
    };
    document.addEventListener('fullscreenchange', onChange);
    if (!shell && !document.fullscreenElement && typeof root.requestFullscreen === 'function') {
      root.requestFullscreen({ navigationUI: 'hide' }).then(() => {
        if (ended) {
          void document.exitFullscreen().catch(() => {});
          return;
        }
        entered = true;
        setFullscreen(true);
      }).catch(() => {
        // No recent tap, or a browser without it: the page's own bars are gone at least.
      });
    }
    return () => {
      ended = true;
      document.removeEventListener('fullscreenchange', onChange);
      if (entered && document.fullscreenElement === root) void document.exitFullscreen().catch(() => {});
      setFullscreen(false);
      apply({ immersive: false });
    };
  }, [immersive, shell]);

  useEffect(() => {
    // Browsers turn the screen only for a page that fills it.
    if (shell || !fullscreen || orientation === 'any') return;
    const screenOrientation = window.screen.orientation as LockableOrientation | undefined;
    if (typeof screenOrientation?.lock !== 'function') return;
    let ended = false;
    screenOrientation.lock(orientation).then(() => {
      if (ended) screenOrientation.unlock();
      else apply({ orientation });
    }).catch(() => {});
    return () => {
      ended = true;
      screenOrientation.unlock();
      apply({ orientation: 'any' });
    };
  }, [shell, fullscreen, orientation]);

  useEffect(() => {
    if (shell || !keepAwake || !('wakeLock' in navigator)) return;
    let ended = false;
    let lock: WakeLockSentinel | null = null;
    const acquire = () => {
      // The browser drops it with the page, so it is asked for again on return.
      if (document.visibilityState !== 'visible' || (lock && !lock.released)) return;
      navigator.wakeLock.request('screen').then((next) => {
        if (ended) {
          void next.release();
          return;
        }
        lock = next;
        apply({ keepAwake: true });
      }).catch(() => {});
    };
    acquire();
    document.addEventListener('visibilitychange', acquire);
    return () => {
      ended = true;
      document.removeEventListener('visibilitychange', acquire);
      void lock?.release();
      apply({ keepAwake: false });
    };
  }, [shell, keepAwake]);
}
