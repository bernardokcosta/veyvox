/**
 * The window controls drawn over the page on Windows and Linux
 * (docs/systems/desktop.md, "Window"). They follow the page's
 * `<meta name="theme-color">`, which the web client keeps on the colour of its
 * top edge in either theme, so no bridge call is involved and a page without
 * the tag, such as the instance picker, gets the dark default.
 */
export const TITLE_BAR_HEIGHT = 32;

const DARK = { color: '#0b0b10', symbolColor: '#d8d8de' } as const;
const DARK_SYMBOLS = '#2c2b39';

/** Overlay colours for a theme colour reported by the page. */
export function titleBarOverlay(themeColor: unknown): { color: string; symbolColor: string; height: number } {
  if (typeof themeColor !== 'string' || !/^#[0-9a-f]{6}$/i.test(themeColor)) return { ...DARK, height: TITLE_BAR_HEIGHT };
  const channels = [1, 3, 5].map((at) => parseInt(themeColor.slice(at, at + 2), 16));
  const [red = 0, green = 0, blue = 0] = channels;
  const bright = red * 0.299 + green * 0.587 + blue * 0.114 > 140;
  return { color: themeColor, symbolColor: bright ? DARK_SYMBOLS : DARK.symbolColor, height: TITLE_BAR_HEIGHT };
}
