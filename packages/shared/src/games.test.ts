import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  GAME_BRIDGE_PROTOCOL_VERSION,
  GAME_ID_PATTERN,
  gameManifestPermissions,
  gameRoomFeatures,
  compareSemver,
  validateGameManifest,
} from './games.ts';

function createValidManifest(): Record<string, unknown> {
  return {
    schemaVersion: 1,
    id: 'juno',
    name: 'Juno',
    version: '1.0.0',
    description: 'Card game for voice channels (2-6 players).',
    author: 'bernardokcosta',
    license: 'AGPL-3.0-only',
    homepage: 'https://github.com/bernardokcosta/Juno',
    minPlayers: 2,
    maxPlayers: 6,
    capabilities: {
      ranking: true,
      bots: true,
    },
    bundle: {
      url: 'https://github.com/bernardokcosta/Juno/releases/download/v1.0.0/juno-plugin-1.0.0.tar.gz',
      sha256: 'a'.repeat(64),
      sizeBytes: 1_234_567,
    },
    entry: {
      server: 'server.mjs',
      client: 'web/index.html',
      icon: 'web/icon.webp',
      cover: 'web/cover.webp',
    },
  };
}

describe('GAME_ID_PATTERN & protocol constants', () => {
  it('exposes protocol version 1 and valid ID regex', () => {
    assert.equal(GAME_BRIDGE_PROTOCOL_VERSION, 1);
    assert.equal(GAME_ID_PATTERN.test('juno'), true);
    assert.equal(GAME_ID_PATTERN.test('chess-960'), true);
    assert.equal(GAME_ID_PATTERN.test('ab'), true);
    assert.equal(GAME_ID_PATTERN.test('a'), false);
    assert.equal(GAME_ID_PATTERN.test('-juno'), false);
    assert.equal(GAME_ID_PATTERN.test('Juno'), false);
    assert.equal(GAME_ID_PATTERN.test('a'.repeat(33)), false);
  });
});

describe('validateGameManifest', () => {
  it('treats a manifest without permissions as asking for the first four, and an empty list as none', () => {
    const legacy = validateGameManifest(createValidManifest());
    assert.ok(legacy.ok);
    assert.equal('apiVersion' in legacy.manifest || 'permissions' in legacy.manifest, false);
    assert.deepEqual(gameManifestPermissions(legacy.manifest), [
      'voice.presence', 'profiles.read', 'ranking.read', 'ranking.write',
    ]);
    assert.deepEqual(gameRoomFeatures(gameManifestPermissions(legacy.manifest)), {});

    const realtime = validateGameManifest({ ...createValidManifest(), permissions: ['realtime.data'] });
    assert.ok(realtime.ok);
    assert.deepEqual(gameRoomFeatures(gameManifestPermissions(realtime.manifest)), { realtime: 1 });

    const none = validateGameManifest({ ...createValidManifest(), apiVersion: 1, permissions: [] });
    assert.ok(none.ok);
    assert.deepEqual(gameManifestPermissions(none.manifest), []);
  });

  it('rejects API versions and permissions this server does not know', () => {
    for (const extra of [{ apiVersion: 2 }, { apiVersion: '1' }, { permissions: ['files.read'] }, { permissions: 'ranking.read' }]) {
      const result = validateGameManifest({ ...createValidManifest(), ...extra });
      assert.equal(result.ok, false, JSON.stringify(extra));
    }
  });

  it('accepts a valid v1 manifest', () => {
    const result = validateGameManifest(createValidManifest());
    assert.equal(result.ok, true);
    if (result.ok) {
      assert.equal(result.manifest.id, 'juno');
      assert.equal(result.manifest.version, '1.0.0');
      assert.equal(result.manifest.schemaVersion, 1);
      assert.equal(result.manifest.capabilities.ranking, true);
      assert.equal(result.manifest.bundle.sha256, 'a'.repeat(64));
    }
  });

  it('normalizes uppercase hex sha256 to lowercase', () => {
    const raw = createValidManifest();
    (raw.bundle as Record<string, unknown>).sha256 = 'ABCDEF0123456789'.repeat(4);
    const result = validateGameManifest(raw);
    assert.equal(result.ok, true);
    if (result.ok) {
      assert.equal(result.manifest.bundle.sha256, 'abcdef0123456789'.repeat(4));
    }
  });

  it('rejects non-object or unsupported schemaVersion', () => {
    assert.equal(validateGameManifest(null).ok, false);
    assert.equal(validateGameManifest('juno').ok, false);
    const wrongSchema = { ...createValidManifest(), schemaVersion: 2 };
    assert.equal(validateGameManifest(wrongSchema).ok, false);
  });

  it('rejects invalid game IDs', () => {
    for (const badId of ['Juno', 'my game', '../juno', 'a'.repeat(33), 'a', '-abc', 'juno_1']) {
      const result = validateGameManifest({ ...createValidManifest(), id: badId });
      assert.equal(result.ok, false, `Expected id "${badId}" to be rejected`);
    }
  });

  it('rejects invalid sha256, semver, sizeBytes, and bundle url', () => {
    const badSha = createValidManifest();
    (badSha.bundle as Record<string, unknown>).sha256 = 'xyz'.repeat(21) + 'a';
    assert.equal(validateGameManifest(badSha).ok, false);

    const shortSha = createValidManifest();
    (shortSha.bundle as Record<string, unknown>).sha256 = 'a'.repeat(63);
    assert.equal(validateGameManifest(shortSha).ok, false);

    for (const badVer of ['v1.0.0', '1.0', '01.0.0', '1.2.3.4', 'latest']) {
      assert.equal(
        validateGameManifest({ ...createValidManifest(), version: badVer }).ok,
        false,
        `Expected version "${badVer}" to be rejected`,
      );
    }

    const zeroSize = createValidManifest();
    (zeroSize.bundle as Record<string, unknown>).sizeBytes = 0;
    assert.equal(validateGameManifest(zeroSize).ok, false);

    const hugeSize = createValidManifest();
    (hugeSize.bundle as Record<string, unknown>).sizeBytes = 104_857_601;
    assert.equal(validateGameManifest(hugeSize).ok, false);

    const badUrl = createValidManifest();
    (badUrl.bundle as Record<string, unknown>).url = 'file:///etc/passwd';
    assert.equal(validateGameManifest(badUrl).ok, false);
  });

  it('rejects invalid player bounds', () => {
    assert.equal(validateGameManifest({ ...createValidManifest(), minPlayers: 0 }).ok, false);
    assert.equal(validateGameManifest({ ...createValidManifest(), minPlayers: 5, maxPlayers: 4 }).ok, false);
    assert.equal(validateGameManifest({ ...createValidManifest(), minPlayers: 1.5 }).ok, false);
  });

  it('rejects path traversal and leading slashes in entry paths', () => {
    for (const field of ['server', 'client', 'icon', 'cover'] as const) {
      for (const badPath of ['../evil.js', 'web/../../secret', '/abs/path.js', 'web\\file.js', './server.mjs', '']) {
        const raw = createValidManifest();
        (raw.entry as Record<string, unknown>)[field] = badPath;
        assert.equal(
          validateGameManifest(raw).ok,
          false,
          `Expected entry.${field} = "${badPath}" to be rejected`,
        );
      }
    }
  });
});

describe('compareSemver', () => {
  it('compares major, minor, and patch numerically', () => {
    assert.equal(compareSemver('1.2.0', '1.10.0'), -1);
    assert.equal(compareSemver('2.0.0', '1.9.9'), 1);
    assert.equal(compareSemver('1.0.0', '1.0.0'), 0);
    assert.equal(compareSemver('1.0.1', '1.0.2'), -1);
    assert.equal(compareSemver('1.0.10', '1.0.2'), 1);
  });

  it('handles prerelease precedence per SemVer 2.0.0', () => {
    assert.equal(compareSemver('1.0.0-alpha.1', '1.0.0'), -1);
    assert.equal(compareSemver('1.0.0', '1.0.0-alpha.1'), 1);
    assert.equal(compareSemver('1.0.0-alpha.2', '1.0.0-alpha.10'), -1);
    assert.equal(compareSemver('1.0.0-beta.1', '1.0.0-alpha.9'), 1);
  });

  it('throws on invalid semver strings', () => {
    assert.throws(() => compareSemver('v1.0.0', '1.0.0'));
    assert.throws(() => compareSemver('1.0.0', 'invalid'));
  });
});
