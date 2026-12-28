import { describe, expect, it } from 'vitest';
import { computeScreenShareFallbackLayer, supportsScreenShareFallbackLayer } from './screenShareFallbackLayer';

const CHROME = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Electron/45.6.1 Safari/537.36';

describe('screen share fallback layer', () => {
  it('halves a 1080p60 share and holds its cost to a fraction', () => {
    expect(computeScreenShareFallbackLayer({ width: 1920, height: 1080 }, { maxBitrate: 10_000_000, maxFramerate: 60 }))
      .toEqual({ scaleResolutionDownBy: 2, maxBitrate: 1_500_000, maxFramerate: 30 });
  });

  it('brings larger and portrait sources down to the same light size', () => {
    const full = { maxBitrate: 20_000_000, maxFramerate: 60 };
    expect(computeScreenShareFallbackLayer({ width: 3840, height: 2160 }, full)?.scaleResolutionDownBy).toBe(4);
    expect(computeScreenShareFallbackLayer({ width: 1080, height: 1920 }, full)?.scaleResolutionDownBy).toBe(2);
  });

  it('never takes more than a quarter of a small custom bitrate, and skips small windows', () => {
    expect(computeScreenShareFallbackLayer({ width: 1280, height: 720 }, { maxBitrate: 2_000_000, maxFramerate: 30 })?.maxBitrate)
      .toBe(500_000);
    expect(computeScreenShareFallbackLayer({ width: 800, height: 500 }, { maxBitrate: 2_000_000, maxFramerate: 30 })).toBeNull();
    expect(computeScreenShareFallbackLayer({}, { maxBitrate: 2_000_000, maxFramerate: 30 })).toBeNull();
  });

  it('is limited to codecs and engines that encode two layers', () => {
    expect(supportsScreenShareFallbackLayer('h264', CHROME)).toBe(true);
    expect(supportsScreenShareFallbackLayer('vp8', CHROME)).toBe(true);
    expect(supportsScreenShareFallbackLayer('vp9', CHROME)).toBe(false);
    expect(supportsScreenShareFallbackLayer('h264', CHROME.replace('Windows NT 10.0; Win64; x64', 'Linux; Android 15'))).toBe(false);
    expect(supportsScreenShareFallbackLayer('h264', 'Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0')).toBe(false);
  });
});
