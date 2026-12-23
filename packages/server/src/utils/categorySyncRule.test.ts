import { describe, it, expect } from 'vitest';
import {
  PermissionBits,
  permissionsToString,
  canonicalOverrideSet,
  followsCategory,
  targetsDifferingFromCategory,
  overrideSetVersion,
} from '@veyvox/shared/src/permissions.js';

// The category sync rule in @veyvox/shared (docs/systems/permissions.md,
// "Channels synced with their category"): a channel is synced
// while its own overrides change nothing its category sets. The
// server's sync route and the client's synced indicator both read it, so it
// is tested once here, as pure functions.

const VIEW = permissionsToString(PermissionBits.VIEW_CHANNEL);
const SEND = permissionsToString(PermissionBits.SEND_MESSAGES);
const row = (targetId: string, allow: string, deny: string, targetType = 'role') => ({ targetType, targetId, allow, deny });

describe('canonicalOverrideSet', () => {
  it('keys rows by target and drops rows that set nothing', () => {
    const set = canonicalOverrideSet([row('a', VIEW, '0'), row('b', '0', '0'), row('a', '0', SEND, 'member')]);
    expect([...set.keys()].sort()).toEqual(['member:a', 'role:a']);
  });

  it('reads bits in canonical form', () => {
    expect(canonicalOverrideSet([row('a', `0${VIEW}`, '')]).get('role:a')).toEqual({ allow: VIEW, deny: '0' });
  });
});

describe('followsCategory', () => {
  it('holds for a channel with no overrides, or with rows that set nothing', () => {
    expect(followsCategory([], [row('a', VIEW, '0')])).toBe(true);
    expect(followsCategory([row('b', '0', '0')], [row('a', VIEW, '0')])).toBe(true);
  });

  it('holds when every channel row repeats the category one', () => {
    const category = [row('a', VIEW, '0'), row('b', '0', SEND)];
    expect(followsCategory([row('b', '0', SEND)], category)).toBe(true);
    expect(followsCategory([row('b', '0', SEND), row('a', `0${VIEW}`, '')], category)).toBe(true);
  });

  it('fails on a different bit, a target the category lacks or another target type', () => {
    expect(followsCategory([row('a', VIEW, '0')], [row('a', '0', VIEW)])).toBe(false);
    expect(followsCategory([row('a', VIEW, '0')], [])).toBe(false);
    expect(targetsDifferingFromCategory([row('a', VIEW, '0', 'member'), row('b', SEND, '0')], [row('a', VIEW, '0'), row('b', SEND, '0')])).toEqual(['member:a']);
  });
});

describe('overrideSetVersion', () => {
  it('is the same for sets that match, whatever the order', () => {
    expect(overrideSetVersion([row('a', VIEW, '0'), row('b', '0', SEND), row('c', '0', '0')]))
      .toBe(overrideSetVersion([row('b', '0', SEND), row('a', `00${VIEW}`, '0')]));
  });

  it('changes when a bit or a target changes', () => {
    const base = overrideSetVersion([row('a', VIEW, '0')]);
    expect(overrideSetVersion([row('a', SEND, '0')])).not.toBe(base);
    expect(overrideSetVersion([row('b', VIEW, '0')])).not.toBe(base);
    expect(overrideSetVersion([])).not.toBe(base);
  });

  it('is 16 hex digits', () => {
    expect(overrideSetVersion([])).toMatch(/^[0-9a-f]{16}$/);
  });
});
