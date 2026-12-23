import { useEffect, useRef } from 'react';
import { useUIStore } from '../stores/uiStore';
import { openBackLayer } from '../utils/mobileHistory';

/**
 * While `open` on a phone, the back button calls `onClose` instead of leaving
 * the screen underneath. Does nothing on desktop.
 */
export function useBackLayer(open: boolean, onClose: () => void): void {
  const active = useUIStore((s) => s.isMobile) && open;
  const close = useRef(onClose);
  useEffect(() => { close.current = onClose; });
  useEffect(() => (active ? openBackLayer(() => close.current()) : undefined), [active]);
}
