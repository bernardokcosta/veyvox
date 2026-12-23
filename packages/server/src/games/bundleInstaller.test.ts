import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { gzipSync } from 'node:zlib';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { GameManifest } from '@veyvox/shared/src/games.js';
import {
  downloadAndExtractBundle,
  extractTarGzSafely,
  fetchGameManifest,
} from './bundleInstaller.js';

interface TarEntrySpec {
  name: string;
  content?: Buffer | string;
  typeflag?: string;
  linkname?: string;
  prefix?: string;
  paxPath?: string;
}

function writeOctal(target: Buffer, offset: number, length: number, value: number): void {
  const encoded = value.toString(8).padStart(length - 1, '0');
  target.write(encoded, offset, length - 1, 'ascii');
  target[offset + length - 1] = 0;
}

function buildTarHeader(spec: {
  name: string;
  size: number;
  typeflag: string;
  linkname?: string;
  prefix?: string;
}): Buffer {
  const header = Buffer.alloc(512, 0);
  header.write(spec.name, 0, 100, 'utf8');
  writeOctal(header, 100, 8, spec.typeflag === '5' ? 0o755 : 0o644);
  writeOctal(header, 108, 8, 0);
  writeOctal(header, 116, 8, 0);
  writeOctal(header, 124, 12, spec.size);
  writeOctal(header, 136, 12, Math.floor(Date.now() / 1000));
  header.fill(0x20, 148, 156);
  header.write(spec.typeflag, 156, 1, 'ascii');
  if (spec.linkname) {
    header.write(spec.linkname, 157, 100, 'utf8');
  }
  header.write('ustar\0', 257, 6, 'ascii');
  header.write('00', 263, 2, 'ascii');
  if (spec.prefix) {
    header.write(spec.prefix, 345, 155, 'utf8');
  }

  let checksum = 0;
  for (let i = 0; i < 512; i += 1) {
    checksum += header[i]!;
  }
  const chksumStr = checksum.toString(8).padStart(6, '0');
  header.write(chksumStr, 148, 6, 'ascii');
  header[154] = 0;
  header[155] = 0x20;
  return header;
}

function buildPaxRecord(key: string, value: string): Buffer {
  const body = ` ${key}=${value}\n`;
  let len = Buffer.byteLength(body, 'utf8') + 1;
  while (true) {
    const record = `${len}${body}`;
    const byteLen = Buffer.byteLength(record, 'utf8');
    if (byteLen === len) {
      return Buffer.from(record, 'utf8');
    }
    len = byteLen;
  }
}

function buildTarGz(entries: TarEntrySpec[]): Buffer {
  const chunks: Buffer[] = [];
  for (const entry of entries) {
    if (entry.paxPath !== undefined) {
      const paxData = buildPaxRecord('path', entry.paxPath);
      chunks.push(
        buildTarHeader({
          name: 'PaxHeader/entry',
          size: paxData.byteLength,
          typeflag: 'x',
        }),
      );
      chunks.push(paxData);
      const paxPad = (512 - (paxData.byteLength % 512)) % 512;
      if (paxPad > 0) chunks.push(Buffer.alloc(paxPad, 0));
    }

    const content =
      entry.content === undefined
        ? Buffer.alloc(0)
        : Buffer.isBuffer(entry.content)
          ? entry.content
          : Buffer.from(entry.content, 'utf8');
    const typeflag = entry.typeflag ?? '0';
    chunks.push(
      buildTarHeader({
        name: entry.name,
        size: content.byteLength,
        typeflag,
        linkname: entry.linkname,
        prefix: entry.prefix,
      }),
    );
    if (content.byteLength > 0) {
      chunks.push(content);
      const pad = (512 - (content.byteLength % 512)) % 512;
      if (pad > 0) chunks.push(Buffer.alloc(pad, 0));
    }
  }
  // Two 512-byte EOF blocks
  chunks.push(Buffer.alloc(1024, 0));
  return gzipSync(Buffer.concat(chunks));
}

function sha256Hex(buffer: Buffer): string {
  return createHash('sha256').update(buffer).digest('hex');
}

function makeManifest(bundleUrl: string, bundleBuffer: Buffer, overrides?: Partial<GameManifest>): GameManifest {
  return {
    schemaVersion: 1,
    id: 'test-game',
    name: 'Test Game',
    version: '1.0.0',
    description: 'A test game plugin',
    author: 'Tester',
    license: 'MIT',
    minPlayers: 2,
    maxPlayers: 8,
    capabilities: { ranking: true, bots: false },
    bundle: {
      url: bundleUrl,
      sha256: sha256Hex(bundleBuffer),
      sizeBytes: bundleBuffer.byteLength,
    },
    entry: {
      server: 'server.mjs',
      client: 'web/index.html',
      icon: 'web/icon.png',
      cover: 'web/cover.png',
    },
    ...overrides,
  };
}

describe('extractTarGzSafely', () => {
  let tmpRoot: string;

  beforeEach(async () => {
    tmpRoot = await fs.mkdtemp(path.join(os.tmpdir(), 'veyvox-bundle-test-'));
  });

  afterEach(async () => {
    await fs.rm(tmpRoot, { recursive: true, force: true });
  });

  it('extracts a valid .tar.gz with nested files and PAX long paths', async () => {
    const longPath = `web/assets/${'a'.repeat(90)}/${'b'.repeat(40)}.txt`;
    const archive = buildTarGz([
      { name: './', typeflag: '5' },
      { name: './server.mjs', content: 'export default function create() {}' },
      { name: 'web/', typeflag: '5' },
      { name: 'web/index.html', content: '<!doctype html><title>Game</title>' },
      { name: 'truncated-name', paxPath: longPath, content: 'long-path-content' },
    ]);

    const destDir = path.join(tmpRoot, 'extracted');
    await extractTarGzSafely(archive, destDir);

    expect(await fs.readFile(path.join(destDir, 'server.mjs'), 'utf8')).toBe(
      'export default function create() {}',
    );
    expect(await fs.readFile(path.join(destDir, 'web', 'index.html'), 'utf8')).toBe(
      '<!doctype html><title>Game</title>',
    );
    expect(await fs.readFile(path.join(destDir, ...longPath.split('/')), 'utf8')).toBe(
      'long-path-content',
    );
  });

  it.each([
    ['../evil.js'],
    ['web/../../evil.js'],
    ['/etc/passwd'],
    ['C:/Windows/evil.js'],
    ['web\\evil.js'],
  ])('rejects path traversal entry %s without writing any files', async maliciousPath => {
    const archive = buildTarGz([
      { name: 'server.mjs', content: 'ok' },
      { name: maliciousPath, content: 'pwned' },
    ]);

    const destDir = path.join(tmpRoot, 'target');
    await expect(extractTarGzSafely(archive, destDir)).rejects.toThrow();

    const entries = await fs.readdir(tmpRoot);
    expect(entries).toEqual([]);
  });

  it('rejects symlink tar entries without writing any files', async () => {
    const archive = buildTarGz([
      { name: 'server.mjs', content: 'ok' },
      { name: 'web/link', typeflag: '2', linkname: '/etc/passwd' },
    ]);

    const destDir = path.join(tmpRoot, 'target');
    await expect(extractTarGzSafely(archive, destDir)).rejects.toThrow(/symlink|unsupported/i);

    const entries = await fs.readdir(tmpRoot);
    expect(entries).toEqual([]);
  });

  it('rejects hardlink tar entries without writing any files', async () => {
    const archive = buildTarGz([
      { name: 'server.mjs', content: 'ok' },
      { name: 'web/hardlink', typeflag: '1', linkname: 'server.mjs' },
    ]);

    const destDir = path.join(tmpRoot, 'target');
    await expect(extractTarGzSafely(archive, destDir)).rejects.toThrow(/hardlink|unsupported/i);

    const entries = await fs.readdir(tmpRoot);
    expect(entries).toEqual([]);
  });

  it('rejects archives whose extracted bytes exceed maxExtractedBytes', async () => {
    const archive = buildTarGz([
      { name: 'server.mjs', content: Buffer.alloc(2048, 0x41) },
    ]);

    const destDir = path.join(tmpRoot, 'target');
    await expect(extractTarGzSafely(archive, destDir, 1024)).rejects.toThrow(/size|limit/i);

    const entries = await fs.readdir(tmpRoot);
    expect(entries).toEqual([]);
  });

  it('rejects gzip decompression bombs exceeding output ceiling', async () => {
    const bomb = gzipSync(Buffer.alloc(2 * 1024 * 1024, 0));
    const destDir = path.join(tmpRoot, 'target');
    await expect(extractTarGzSafely(bomb, destDir, 1024)).rejects.toThrow();

    const entries = await fs.readdir(tmpRoot);
    expect(entries).toEqual([]);
  });
});

describe('fetchGameManifest and downloadAndExtractBundle', () => {
  let tmpRoot: string;
  let server: http.Server;
  let baseUrl: string;
  let validBundle: Buffer;
  let missingClientBundle: Buffer;
  let missingServerBundle: Buffer;
  let largeBundle: Buffer;
  let currentManifest: GameManifest;
  let currentEtag: string;

  beforeEach(async () => {
    tmpRoot = await fs.mkdtemp(path.join(os.tmpdir(), 'veyvox-fetch-test-'));
    validBundle = buildTarGz([
      { name: 'server.mjs', content: 'export default () => ({});' },
      { name: 'web/index.html', content: '<h1>Hello</h1>' },
      { name: 'web/icon.png', content: 'PNG' },
      { name: 'web/cover.png', content: 'PNG' },
    ]);
    missingClientBundle = buildTarGz([
      { name: 'server.mjs', content: 'export default () => ({});' },
    ]);
    missingServerBundle = buildTarGz([
      { name: 'web/index.html', content: '<h1>Hello</h1>' },
    ]);
    // Uncompressible-ish payload > 512 KB (default safeFetch limit) to verify maxBytes override
    const randomLike = Buffer.alloc(600_000);
    for (let i = 0; i < randomLike.length; i += 1) {
      randomLike[i] = (i * 31 + (i >> 7)) & 0xff;
    }
    largeBundle = buildTarGz([
      { name: 'server.mjs', content: 'export default () => ({});' },
      { name: 'web/index.html', content: '<h1>Large</h1>' },
      { name: 'web/data.bin', content: randomLike },
    ]);
    currentEtag = '"v1-etag"';

    server = http.createServer((req, res) => {
      if (req.url === '/manifest.json') {
        if (req.headers['if-none-match'] === currentEtag) {
          res.writeHead(304, { etag: currentEtag });
          res.end();
          return;
        }
        res.writeHead(200, {
          'content-type': 'application/json',
          etag: currentEtag,
        });
        res.end(JSON.stringify(currentManifest));
        return;
      }
      if (req.url === '/invalid-manifest.json') {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ schemaVersion: 999 }));
        return;
      }
      if (req.url === '/bundle.tar.gz') {
        res.writeHead(200, { 'content-type': 'application/gzip' });
        res.end(validBundle);
        return;
      }
      if (req.url === '/missing-client.tar.gz') {
        res.writeHead(200, { 'content-type': 'application/gzip' });
        res.end(missingClientBundle);
        return;
      }
      if (req.url === '/missing-server.tar.gz') {
        res.writeHead(200, { 'content-type': 'application/gzip' });
        res.end(missingServerBundle);
        return;
      }
      if (req.url === '/large.tar.gz') {
        res.writeHead(200, { 'content-type': 'application/gzip' });
        res.end(largeBundle);
        return;
      }
      res.writeHead(404);
      res.end('not found');
    });

    await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
    const port = (server.address() as AddressInfo).port;
    baseUrl = `http://127.0.0.1:${port}`;
    currentManifest = makeManifest(`${baseUrl}/bundle.tar.gz`, validBundle);
  });

  afterEach(async () => {
    server.closeAllConnections();
    await new Promise<void>(resolve => server.close(() => resolve()));
    await fs.rm(tmpRoot, { recursive: true, force: true });
  });

  it('fetchGameManifest returns ok on 200 with valid manifest and etag', async () => {
    const result = await fetchGameManifest(`${baseUrl}/manifest.json`, { allowLoopbackDev: true });
    expect(result.status).toBe('ok');
    if (result.status === 'ok') {
      expect(result.manifest.id).toBe('test-game');
      expect(result.manifest.version).toBe('1.0.0');
      expect(result.etag).toBe(currentEtag);
    }
  });

  it('fetchGameManifest returns not_modified on 304 when etag matches', async () => {
    const result = await fetchGameManifest(`${baseUrl}/manifest.json`, {
      etag: currentEtag,
      allowLoopbackDev: true,
    });
    expect(result).toEqual({ status: 'not_modified' });
  });

  it('fetchGameManifest rejects invalid manifest payload', async () => {
    await expect(
      fetchGameManifest(`${baseUrl}/invalid-manifest.json`, { allowLoopbackDev: true }),
    ).rejects.toThrow(/manifest/i);
  });

  it('downloadAndExtractBundle verifies SHA-256 and extracts valid bundle atomically', async () => {
    const targetDir = path.join(tmpRoot, 'games', 'test-game', '1.0.0');
    await downloadAndExtractBundle(currentManifest, targetDir, { allowLoopbackDev: true });

    expect(await fs.readFile(path.join(targetDir, 'server.mjs'), 'utf8')).toBe(
      'export default () => ({});',
    );
    expect(await fs.readFile(path.join(targetDir, 'web', 'index.html'), 'utf8')).toBe(
      '<h1>Hello</h1>',
    );
  });

  it('downloadAndExtractBundle rejects SHA-256 mismatch before extraction', async () => {
    const badManifest = makeManifest(`${baseUrl}/bundle.tar.gz`, validBundle, {
      bundle: {
        url: `${baseUrl}/bundle.tar.gz`,
        sha256: '0'.repeat(64),
        sizeBytes: validBundle.byteLength,
      },
    });
    const targetDir = path.join(tmpRoot, 'games', 'test-game', '1.0.0');

    await expect(
      downloadAndExtractBundle(badManifest, targetDir, { allowLoopbackDev: true }),
    ).rejects.toThrow(/sha-?256/i);

    await expect(fs.access(targetDir)).rejects.toThrow();
  });

  it.each([1, -1])('downloadAndExtractBundle rejects a download whose size differs from sizeBytes (%i)', async (off) => {
    const badManifest = makeManifest(`${baseUrl}/bundle.tar.gz`, validBundle, {
      bundle: { ...currentManifest.bundle, sizeBytes: validBundle.byteLength + off },
    });
    const targetDir = path.join(tmpRoot, 'games', 'test-game', '1.0.0');
    await expect(
      downloadAndExtractBundle(badManifest, targetDir, { allowLoopbackDev: true }),
    ).rejects.toThrow(/size|large|exceed/i);
    await expect(fs.access(targetDir)).rejects.toThrow();
  });

  it('downloadAndExtractBundle rejects bundle missing entry.client without leaving partial files', async () => {
    const manifest = makeManifest(`${baseUrl}/missing-client.tar.gz`, missingClientBundle);
    const targetDir = path.join(tmpRoot, 'games', 'test-game', '1.0.0');

    await expect(
      downloadAndExtractBundle(manifest, targetDir, { allowLoopbackDev: true }),
    ).rejects.toThrow(/entry\.client/i);

    await expect(fs.access(targetDir)).rejects.toThrow();
    const parentEntries = await fs.readdir(path.dirname(targetDir));
    expect(parentEntries).toEqual([]);
  });

  it('downloadAndExtractBundle rejects bundle missing entry.server without leaving partial files', async () => {
    const manifest = makeManifest(`${baseUrl}/missing-server.tar.gz`, missingServerBundle);
    const targetDir = path.join(tmpRoot, 'games', 'test-game', '1.0.0');

    await expect(
      downloadAndExtractBundle(manifest, targetDir, { allowLoopbackDev: true }),
    ).rejects.toThrow(/entry\.server/i);

    await expect(fs.access(targetDir)).rejects.toThrow();
    const parentEntries = await fs.readdir(path.dirname(targetDir));
    expect(parentEntries).toEqual([]);
  });

  it('downloadAndExtractBundle allows bundles larger than default 512 KB safeFetch cap via maxBytes', async () => {
    const manifest = makeManifest(`${baseUrl}/large.tar.gz`, largeBundle);
    const targetDir = path.join(tmpRoot, 'games', 'test-game', '1.0.0');

    await downloadAndExtractBundle(manifest, targetDir, { allowLoopbackDev: true });
    expect(await fs.readFile(path.join(targetDir, 'web', 'index.html'), 'utf8')).toBe(
      '<h1>Large</h1>',
    );
  });

  it('rejects loopback URLs when allowLoopbackDev is false or NODE_ENV is production, and still blocks non-loopback private IPs', async () => {
    await expect(fetchGameManifest(`${baseUrl}/manifest.json`)).rejects.toThrow(
      'Private IP not allowed',
    );

    await expect(
      fetchGameManifest('http://10.0.0.1/manifest.json', { allowLoopbackDev: true }),
    ).rejects.toThrow('Private IP not allowed');
    await expect(
      fetchGameManifest('http://169.254.169.254/latest/meta-data/', { allowLoopbackDev: true }),
    ).rejects.toThrow('Private IP not allowed');

    const prevEnv = process.env.NODE_ENV;
    process.env.NODE_ENV = 'production';
    try {
      await expect(
        fetchGameManifest(`${baseUrl}/manifest.json`, { allowLoopbackDev: true }),
      ).rejects.toThrow('Private IP not allowed');
    } finally {
      process.env.NODE_ENV = prevEnv;
    }
  });
});
