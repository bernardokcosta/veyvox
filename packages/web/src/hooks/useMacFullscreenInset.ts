import { isElectronMac } from '../platform/platform';
import { useFullscreenElement } from './usePortalContainer';

/**
 * Whether the top of the screen belongs to macOS right now: the desktop app
 * on macOS with an element in fullscreen (a call or a stream). macOS then
 * slides its menu bar and the window's title bar down over the top of the
 * screen as soon as the pointer comes near, and they cover anything placed
 * there, so clicks never reach it. While this is true the fullscreen call
 * leaves that band empty (`MAC_FULLSCREEN_CALL_CLASS`) and shows its header
 * as a row under it, above the tiles, instead of floating over them.
 */
export function useMacFullscreenInset(): boolean {
  const fullscreenElement = useFullscreenElement();
  return fullscreenElement !== null && isElectronMac();
}

/**
 * Classes of the call container while `useMacFullscreenInset()` holds.
 *
 * The padding is the empty band: the menu bar (about 37px on a Mac with a
 * notch) plus the title bar (about 33px), measured on a MacBook in
 * fullscreen. macOS draws it, so it does not grow with the interface scale
 * (`zoom` on the page): it is divided by `--interface-scale` to stay that size
 * on screen, as `--titlebar-inset` does.
 *
 * `--call-chrome-top` is where the tile's own chrome starts. It defaults to
 * just below the floating header; here the header is a row above the grid.
 */
export const MAC_FULLSCREEN_CALL_CLASS = 'pt-[calc(70px/var(--interface-scale))] [--call-chrome-top:0.75rem]';
