import { describe, expect, it } from 'vitest';
import { titleBarOverlay } from './titleBarTheme';

const dark = { color: '#0b0b10', symbolColor: '#d8d8de', height: 32 };

describe('titleBarOverlay', () => {
  it('uses dark symbols on a light page and light ones on a dark page', () => {
    expect(titleBarOverlay('#d4d4e2')).toEqual({ color: '#d4d4e2', symbolColor: '#2c2b39', height: 32 });
    expect(titleBarOverlay('#0b0b10')).toEqual(dark);
  });

  it('falls back to the dark default without a usable colour', () => {
    for (const value of [null, undefined, '', 'red', '#fff', '#12345g', 7]) expect(titleBarOverlay(value)).toEqual(dark);
  });
});
