import { afterEach, describe, expect, it, vi } from 'vitest';
import { normalizeScreenShareCodec, resolveScreenShareCodec } from './screenShareCodec';

afterEach(() => vi.unstubAllGlobals());

function capabilities(mimeTypes: string[]) {
  vi.stubGlobal('RTCRtpSender', {
    getCapabilities: vi.fn(() => ({ codecs: mimeTypes.map((mimeType) => ({ mimeType })) })),
  });
}

describe('the codec a share goes out with', () => {
  it('is the chosen one where the browser can encode it, and VP8 where it cannot', () => {
    capabilities(['video/VP8', 'video/H264']);
    expect(resolveScreenShareCodec('h264')).toBe('h264');
    expect(resolveScreenShareCodec('vp9')).toBe('vp8');
  });

  it('is H.264 when left to us, which video chips encode', () => {
    capabilities(['video/VP8', 'video/VP9', 'video/H264']);
    expect(resolveScreenShareCodec('auto')).toBe('h264');
  });

  it('is VP8 in Firefox when left to us, but the choice counts', () => {
    capabilities(['video/VP8', 'video/VP9', 'video/H264']);
    vi.stubGlobal('navigator', { userAgent: 'Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0' });
    expect(resolveScreenShareCodec('auto')).toBe('vp8');
    expect(resolveScreenShareCodec('vp9')).toBe('vp9');
  });

  it('is always VP8 from the Android app', () => {
    capabilities(['video/H264', 'video/VP9']);
    vi.stubGlobal('navigator', { userAgent: 'Mozilla/5.0 (Linux; Android 17) VeyvoxAndroid/1' });
    for (const codec of ['auto', 'h264', 'vp9'] as const) expect(resolveScreenShareCodec(codec)).toBe('vp8');
  });

  it.each([undefined, {}, { getCapabilities: () => null }])('trusts the choice where the browser does not tell (%j)', (sender) => {
    vi.stubGlobal('RTCRtpSender', sender);
    expect(resolveScreenShareCodec('vp9')).toBe('vp9');
  });
});

describe('stored screen-share codecs', () => {
  it.each(['vp9', 'h264', 'auto'] as const)('preserves %s', (codec) => {
    expect(normalizeScreenShareCodec(codec)).toBe(codec);
  });

  it('leaves the choice to us where H.265 was chosen, which is gone', () => {
    expect(normalizeScreenShareCodec('h265')).toBe('auto');
  });

  it.each([undefined, null, '', 'hevc', 'vp8', 'av1', 265, {}])('defaults invalid value %j to VP9', (value) => {
    expect(normalizeScreenShareCodec(value)).toBe('vp9');
  });
});
