import { expect, it } from 'vitest';
import { readableColor } from './readableColor';

it('shows a role colour as chosen in the dark theme', () => {
  expect(readableColor('#ffe066', 'dark')).toBe('#ffe066');
});

it.each(['#ffe066', '#ffffff', '#a8d8c0', '#5bcefa'])('darkens %s until it reads on a light surface', (color) => {
  const result = readableColor(color, 'light');
  expect(result).not.toBe(color);
  const [r, g, b] = [1, 3, 5].map((at) => parseInt(result.slice(at, at + 2), 16) / 255) as [number, number, number];
  const linear = (value: number) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
  const luminance = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
  expect(0.94 / (luminance + 0.05)).toBeGreaterThanOrEqual(4.5);
});

it('leaves a colour that already reads, and anything it cannot parse', () => {
  expect(readableColor('#1a1a80', 'light')).toBe('#1a1a80');
  expect(readableColor('var(--accent)', 'light')).toBe('var(--accent)');
  expect(readableColor(null, 'light')).toBeNull();
  expect(readableColor(undefined, 'light')).toBeUndefined();
});
