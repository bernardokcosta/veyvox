import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import sharp from 'sharp';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { generateThumbnail, probeImageDimensions } from './thumbnail.js';

// An upload is renamed right after it was read here. Windows refuses to rename
// a file the image library still holds open, which it did for WebP: every
// cropped avatar failed. Elsewhere this passes either way.
let dir: string;
beforeEach(() => { dir = fs.mkdtempSync(path.join(os.tmpdir(), 'thumb-lock-')); });
afterEach(() => { fs.rmSync(dir, { recursive: true, force: true }); });

it.each([[256, null], [1200, 'staged_thumb.webp']])('leaves a WebP %i px wide free to be renamed', async (width, thumbnail) => {
  const staged = path.join(dir, 'staged');
  fs.writeFileSync(staged, await sharp({ create: { width, height: width, channels: 3, background: '#7c6cf6' } }).webp().toBuffer());
  expect(await generateThumbnail(staged, 'image/webp', dir)).toBe(thumbnail);
  expect(await probeImageDimensions(staged)).toEqual({ width, height: width });
  fs.renameSync(staged, path.join(dir, 'stored.webp'));
  if (thumbnail) fs.renameSync(path.join(dir, thumbnail), path.join(dir, 'stored_thumb.webp'));
});
