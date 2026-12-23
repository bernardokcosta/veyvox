import { useCallback } from 'react';
import { useTheme, type Theme } from '../stores/themeStore';

/**
 * Role and owner colours are chosen by people who were looking at a dark
 * screen, so most are pastels that vanish on white. In the light theme a name
 * keeps its hue and is darkened just until it reads; the dark theme shows the
 * colour as chosen.
 */

const HEX = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i;
/** WCAG AA for text of any size. */
const MIN_CONTRAST = 4.5;
/** Luminance of the light theme's side panels, the darkest surface a name sits on. */
const LIGHT_SURFACE_LUMINANCE = 0.89;

function luminance(channels: readonly number[]): number {
  const [r = 0, g = 0, b = 0] = channels.map((channel) => {
    const value = channel / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

const cache = new Map<string, string>();

function darkened(color: string): string {
  const known = cache.get(color);
  if (known !== undefined) return known;
  const match = HEX.exec(color);
  let result = color;
  if (match) {
    let channels = match.slice(1).map((part) => parseInt(part, 16));
    while ((LIGHT_SURFACE_LUMINANCE + 0.05) / (luminance(channels) + 0.05) < MIN_CONTRAST) {
      channels = channels.map((channel) => Math.floor(channel * 0.94));
    }
    result = `#${channels.map((channel) => channel.toString(16).padStart(2, '0')).join('')}`;
  }
  cache.set(color, result);
  return result;
}

/** `color` as text on the theme's surfaces. Anything but a six-digit hex colour is returned as it is. */
export function readableColor<T extends string | null | undefined>(color: T, theme: Theme): T | string {
  return color && theme === 'light' ? darkened(color) : color;
}

/** `readableColor` for the theme on screen. */
export function useReadableColor(): <T extends string | null | undefined>(color: T) => T | string {
  const theme = useTheme();
  return useCallback((color) => readableColor(color, theme), [theme]);
}
