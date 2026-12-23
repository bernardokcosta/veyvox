import { useEffect, useRef } from 'react';
import { useUIStore } from '../stores/uiStore';
import { isTouchFirst } from '../platform/touchInput';
import { openBackLayer } from '../utils/mobileHistory';

/**
 * While `open` on a phone or tablet, the back button calls `onClose` instead of
 * leaving the screen underneath. Does nothing on desktop.
 */
export function useBackLayer(open: boolean, onClose: () => void): void {
  const isMobile = useUIStore((s) => s.isMobile);
  const active = open && (isMobile || isTouchFirst());
  const close = useRef(onClose);
  useEffect(() => { close.current = onClose; });
  useEffect(() => (active ? openBackLayer(() => close.current()) : undefined), [active]);
}
