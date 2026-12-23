import { useCallback, useEffect, useRef } from 'react';
import type { MouseEvent } from 'react';
import { useVoiceStore } from '../stores/voiceStore';
import { toggleStreamFullscreen } from '../utils/voiceActions';

/**
 * How long a single click on a fullscreen-capable focused stream waits
 * before returning to the grid. That click may be the first half of a
 * double-click toggling fullscreen; acting on it at once would flash the grid
 * before the second click lands. Clicks elsewhere are never delayed.
 */
export const FOCUSED_STREAM_CLICK_DELAY_MS = 300;

/**
 * Click handling for streams that can go fullscreen on their own: a corner
 * button, and a double-click on the stream. Callers use it only for tiles
 * that qualify; every other tile keeps its plain click.
 */
export function useStreamFullscreenClicks() {
  const focusedParticipantId = useVoiceStore((s) => s.focusedParticipantId);
  const pendingUnfocusRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  // Set when a fullscreen button press opened the current click sequence. The
  // second click of a double-click on that button usually lands on the tile
  // (the button moves when the layout changes) and must not toggle back.
  const buttonOpenedSequenceRef = useRef(false);

  const cancelPendingUnfocus = useCallback(() => {
    if (pendingUnfocusRef.current !== null) {
      clearTimeout(pendingUnfocusRef.current);
      pendingUnfocusRef.current = null;
    }
  }, []);

  // A pending return to the grid belongs to the tile it was scheduled on: a
  // focus change (Grid button, strip click, stream ended) or unmount drops it.
  useEffect(() => cancelPendingUnfocus, [focusedParticipantId, cancelPendingUnfocus]);

  /**
   * True when this click is the second click of a double-click that should
   * toggle fullscreen. The browser counts clicks in `detail` (1, 2, 3...),
   * across re-renders as long as the pointer stays put, which is what lets
   * the second click land on the focused view the first click just opened.
   * A first click clears the button flag: a new sequence has started.
   */
  const isFullscreenDoubleClick = (e: MouseEvent): boolean => {
    if (e.detail <= 1) {
      buttonOpenedSequenceRef.current = false;
      return false;
    }
    return e.detail === 2 && !buttonOpenedSequenceRef.current;
  };

  const onFullscreenButton = (e: MouseEvent<HTMLButtonElement>, tileKey: string) => {
    // Never let the press reach the tile's own click handling.
    e.stopPropagation();
    // A further click of a multi-click on the button itself: the first
    // click already toggled.
    if (e.detail > 1) return;
    // Mouse presses (detail 1) release focus so `focus-within` does not pin
    // the fullscreen chrome open; keyboard activation (detail 0) keeps it.
    if (e.detail === 1) e.currentTarget.blur();
    buttonOpenedSequenceRef.current = e.detail === 1;
    cancelPendingUnfocus();
    toggleStreamFullscreen(tileKey);
  };

  const onFocusedStreamClick = (e: MouseEvent, tileKey: string) => {
    const toggles = isFullscreenDoubleClick(e);
    cancelPendingUnfocus();
    if (toggles) {
      toggleStreamFullscreen(tileKey);
      return;
    }
    // Third and later clicks, or the second click after a button press.
    if (e.detail > 1) return;
    pendingUnfocusRef.current = setTimeout(() => {
      pendingUnfocusRef.current = null;
      const { focusedParticipantId: current, setFocusedParticipant } = useVoiceStore.getState();
      if (current === tileKey) setFocusedParticipant(null);
    }, FOCUSED_STREAM_CLICK_DELAY_MS);
  };

  return { isFullscreenDoubleClick, onFullscreenButton, onFocusedStreamClick };
}
