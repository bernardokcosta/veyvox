import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const ROOT = path.resolve(import.meta.dirname, '..');
const read = (name) => fs.readFileSync(path.join(ROOT, name), 'utf8');
const READMES = ['README.md', 'README.pt-BR.md'];

/** Where the name of up to 1.18 has a reason to be. */
const MAY_SAY_IT = [
  // Whose work Veyvox is made from.
  'NOTICE', ...READMES, 'docs/decisions/0002-dm-conversation-identity.md',
  // Its first line stays, or git could not merge what operators wrote beside it.
  'Caddyfile',
  // Servers of 1.x, their data and how they become a new one.
  'install.sh', 'update.sh', 'restore.sh', 'docker-compose.yml', '.github/workflows/docker-publish.yml',
  'scripts/ops/from-1.x.sh', 'scripts/check-image.sh', 'scripts/fixtures/', /^scripts\/[\w.-]+\.test\.mjs$/,
  'crates/server/src/config.rs', 'crates/store/src/backups.rs', 'crates/store/src/convert.rs',
  'crates/store/tests/convert.rs', 'crates/store/tests/fixtures/legacy.sql',
  '.github/release-notes/',
  'docs/systems/deployment.md', 'docs/systems/database.md', 'docs/systems/admin.md', 'docs/systems/server.md',
  // Desktop apps of 1.x: what is installed, its profile, and what it says to the web client.
  'packages/desktop/', 'scripts/verify-installed-update.mjs', 'docs/systems/clients.md', 'docs/systems/desktop.md', 'docs/systems/desktop-security.md',
  /^packages\/web\/src\/platform\//, /^packages\/web\/src\/utils\/sdrScreenCapture/,
  // The packages that take the place of those apps, and what they take over.
  'crates/package/', 'crates/platform/src/identity.rs', 'crates/platform/src/links.rs',
  'crates/old-app/src/', 'crates/desktop/src/adoption.rs', /^crates\/platform\/src\/system\/\w+\/autostart\.rs$/,
  // What a browser kept.
  'packages/web/public/page-init.js', 'crates/web/page/start.js',
  // The key on the keyboard.
  /^packages\/web\/src\/locales\/\w[\w-]*\/voice\.json$/, /^packages\/web\/src\/i18n\/\w+Content\.test\.ts$/,
  'scripts/i18n-allowlist.json', 'docs/systems/localization.md', 'docs/systems/design-system.md',
  'crates/android/src/keys.rs', 'crates/embed/src/input.rs', 'crates/embed/src/keys.rs', 'crates/platform/src/keys/places.rs', 'crates/ui/src/adoption/mod.rs', 'crates/ui/src/soundboard/card.rs', 'crates/ui/src/soundboard/kept.rs',
  'vendor/blitz-dom/src/node/text.rs',
  'packages/web/src/components/voice/SoundboardCard.tsx', 'packages/web/src/utils/soundboardShortcuts.ts',
  /^packages\/web\/src\/components\/(chat\/composerMentions|modals\/ChannelTopicEditor)\.test\.tsx?$/,
];
const allows = (rule, file) => (
  rule instanceof RegExp ? rule.test(file) : rule.endsWith('/') ? file.startsWith(rule) : file === rule
);

/** Tracked files, and new ones that git would add. */
function files() {
  const list = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard'], { cwd: ROOT, encoding: 'utf8' });
  return list.split('\n').filter((name) => name !== '' && fs.existsSync(path.join(ROOT, name)));
}

test('the name of up to 1.18 is only where old data, old apps or credits need it', () => {
  const named = files().filter((name) => (
    /backspace/i.test(name) || (!/\.(png|ico|icns|mp3|wav|ogg|woff2?|wasm)$/.test(name) && /backspace/i.test(read(name)))
  ));

  assert.deepEqual(named.filter((name) => !MAY_SAY_IT.some((rule) => allows(rule, name))), []);
  const unused = MAY_SAY_IT.filter((rule) => !named.some((name) => allows(rule, name)));
  assert.deepEqual(unused.map(String), [], 'these do not need their exception any more');
});

test('people read Veyvox in every language', () => {
  for (const language of fs.readdirSync(path.join(ROOT, 'packages/web/src/locales'))) {
    const folder = `packages/web/src/locales/${language}`;
    assert.equal(JSON.parse(read(`${folder}/common.json`)).appName, 'Veyvox', language);

    for (const name of fs.readdirSync(path.join(ROOT, folder))) {
      const texts = JSON.parse(read(`${folder}/${name}`));
      // The hint is about the key.
      delete texts.soundboard?.shortcutHint;
      assert.doesNotMatch(JSON.stringify(texts), /backspace/i, `${folder}/${name}`);
    }
  }
});

test('the original author has the credit the licence asks for', () => {
  for (const name of ['NOTICE', ...READMES]) {
    const text = read(name);
    for (const credit of ['Jannis Braun', 'https://github.com/TheZwiss/backspace']) {
      assert.ok(text.includes(credit), `${name}: ${credit}`);
    }
  }
  assert.ok(read('NOTICE').includes('Copyright (c) 2026 Jannis Braun'));
  assert.match(read('LICENSE'), /GNU AFFERO GENERAL PUBLIC LICENSE/);
});
