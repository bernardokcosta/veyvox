import { describe, expect, it } from 'vitest';
import { normalizeDeepLink } from './deepLinks';
import { OLD_LINK_SCHEME } from './legacyNames';

describe('bounded desktop deep links', () => {
  it.each(['veyvox', OLD_LINK_SCHEME])('hands a %s link over in the scheme every web client knows', scheme => {
    expect(normalizeDeepLink(`${scheme}://join/abc`)).toBe(`${OLD_LINK_SCHEME}://join/abc`);
    expect(normalizeDeepLink(`${scheme}://join/abc@peer.example:443`)).toBe(`${OLD_LINK_SCHEME}://join/abc@peer.example:443`);
    expect(normalizeDeepLink(`${scheme}://channel/space/channel`)).toBe(`${OLD_LINK_SCHEME}://channel/space/channel`);
    expect(normalizeDeepLink(`${scheme}://channel/@me/dm`)).toBe(`${OLD_LINK_SCHEME}://channel/@me/dm`);
  });
  it.each(['https://join/abc', 'veyvox://join/', 'veyvox://unknown/abc', 'veyvox://join/abc/extra', 'veyvox://join:80/abc', 'veyvox://user@join/abc', 'veyvox://join/abc?q=1', 'veyvox://join/abc#', 'veyvox://channel/s/c/extra', 'veyvox://join/%2e%2e', 'veyvox://join/a%2fb', 'veyvox://join/abc@host/path', 'veyvox://join/abc@user@host', 'veyvox://join/abc@host:99999', 'veyvox://join/a\\b', ' veyvox://join/abc', 'veyvox://join/abc\n', 'veyvox://join/%zz'])('refuses %j', input => {
    expect(normalizeDeepLink(input)).toBeNull();
  });
});
