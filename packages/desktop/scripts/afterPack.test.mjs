import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import afterPack from './afterPack.js';

test('the old Linux program name leads to the new program', (t) => {
  const appOutDir = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-linux-package-'));
  t.after(() => fs.rmSync(appOutDir, { recursive: true, force: true }));
  // Creating a link needs a privilege on Windows, so only the request is checked there.
  const links = [];
  t.mock.method(fs, 'symlinkSync', (target, link) => { links.push([target, link]); });

  afterPack.linkOldLinuxExecutable(appOutDir, 'veyvox');
  // Relative, so it works in the packaged folder wherever that is installed.
  assert.deepEqual(links, [['veyvox', path.join(appOutDir, 'Backspace Fork')]]);
});
