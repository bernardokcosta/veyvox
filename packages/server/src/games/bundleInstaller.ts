import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';
import { gunzipSync } from 'node:zlib';
import {
  GAME_MAX_BUNDLE_BYTES,
  validateGameManifest,
  type GameManifest,
} from '@veyvox/shared/src/games.js';
import { safeFetch } from '../utils/ssrf.js';
import { readSigningKey } from './manifestSignature.js';

const MANIFEST_MAX_BYTES = 512_000;
const BUNDLE_DOWNLOAD_TIMEOUT_MS = 60_000;
const TAR_BLOCK_SIZE = 512;
const MAX_TAR_ENTRIES = 10_000;

export type FetchGameManifestResult =
  | { status: 'not_modified' }
  | {
      status: 'ok';
      manifest: GameManifest;
      etag: string | null;
      /** SHA-256 of the manifest as it was served. */
      hash: string;
      /** Key of a verified signature, null for an unsigned manifest. */
      signingKey: string | null;
    };

export interface FetchGameManifestOptions {
  etag?: string | null;
  allowLoopbackDev?: boolean;
}

export interface DownloadBundleOptions {
  maxBytes?: number;
  allowLoopbackDev?: boolean;
}

interface ParsedTarEntry {
  kind: 'file' | 'directory';
  segments: string[];
  data: Buffer;
}

function readNullTerminatedString(buf: Buffer, start: number, length: number): string {
  const slice = buf.subarray(start, start + length);
  const zeroIndex = slice.indexOf(0);
  const end = zeroIndex === -1 ? slice.length : zeroIndex;
  return slice.subarray(0, end).toString('utf8');
}

function parseTarNumber(buf: Buffer, start: number, length: number): number {
  const slice = buf.subarray(start, start + length);
  if (slice.length === 0) {
    throw new Error('Invalid tar numeric field');
  }
  // GNU base-256 encoding when high bit of first byte is set
  if ((slice[0]! & 0x80) !== 0) {
    if ((slice[0]! & 0x40) !== 0) {
      throw new Error('Negative tar numeric field not allowed');
    }
    let value = slice[0]! & 0x3f;
    for (let i = 1; i < slice.length; i += 1) {
      value = value * 256 + slice[i]!;
      if (!Number.isSafeInteger(value)) {
        throw new Error('Tar numeric field overflow');
      }
    }
    return value;
  }

  const raw = readNullTerminatedString(buf, start, length).trim();
  if (raw === '') return 0;
  if (!/^[0-7]+$/.test(raw)) {
    throw new Error(`Invalid tar octal field: "${raw}"`);
  }
  const value = Number.parseInt(raw, 8);
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new Error('Tar numeric field overflow');
  }
  return value;
}

function isZeroBlock(buf: Buffer, offset: number): boolean {
  for (let i = 0; i < TAR_BLOCK_SIZE; i += 1) {
    if (buf[offset + i] !== 0) return false;
  }
  return true;
}

function verifyTarChecksum(buf: Buffer, offset: number): void {
  const expected = parseTarNumber(buf, offset + 148, 8);
  let unsignedSum = 0;
  for (let i = 0; i < TAR_BLOCK_SIZE; i += 1) {
    const byte = i >= 148 && i < 156 ? 0x20 : buf[offset + i]!;
    unsignedSum += byte;
  }
  if (unsignedSum !== expected) {
    throw new Error('Invalid tar header checksum');
  }
}

function parsePaxRecords(data: Buffer): Record<string, string> {
  const result: Record<string, string> = {};
  let offset = 0;
  while (offset < data.byteLength) {
    const spaceIdx = data.indexOf(0x20, offset);
    if (spaceIdx === -1) {
      throw new Error('Malformed PAX extended header');
    }
    const lenStr = data.subarray(offset, spaceIdx).toString('ascii');
    if (!/^[1-9]\d*$/.test(lenStr)) {
      throw new Error('Invalid PAX record length');
    }
    const recordLen = Number.parseInt(lenStr, 10);
    if (!Number.isSafeInteger(recordLen) || offset + recordLen > data.byteLength) {
      throw new Error('Truncated PAX extended header');
    }
    const recordEnd = offset + recordLen;
    if (data[recordEnd - 1] !== 0x0a) {
      throw new Error('PAX record missing trailing newline');
    }
    const body = data.subarray(spaceIdx + 1, recordEnd - 1).toString('utf8');
    const eqIdx = body.indexOf('=');
    if (eqIdx > 0) {
      const key = body.slice(0, eqIdx);
      const value = body.slice(eqIdx + 1);
      result[key] = value;
    }
    offset = recordEnd;
  }
  return result;
}

function validateAndSplitTarPath(rawPath: string, isDirectory: boolean): string[] | null {
  if (rawPath.length === 0) {
    throw new Error('Empty tar entry path');
  }
  if (rawPath.includes('\0')) {
    throw new Error('Tar entry path contains NUL byte');
  }
  if (rawPath.includes('\\')) {
    throw new Error(`Unsafe tar entry path containing backslash: ${rawPath}`);
  }
  if (rawPath.startsWith('/')) {
    throw new Error(`Absolute tar entry path not allowed: ${rawPath}`);
  }
  if (/^[a-zA-Z]:/.test(rawPath)) {
    throw new Error(`Windows drive path not allowed in tar entry: ${rawPath}`);
  }

  let normalized = rawPath;
  while (normalized.startsWith('./')) {
    normalized = normalized.slice(2);
  }
  if (isDirectory && normalized.endsWith('/')) {
    normalized = normalized.slice(0, -1);
  }
  if (normalized === '' || normalized === '.') {
    if (isDirectory) return null; // Root directory entry (e.g. "./")
    throw new Error(`Unsafe tar entry path: ${rawPath}`);
  }

  const segments = normalized.split('/');
  for (const segment of segments) {
    if (segment === '' || segment === '.' || segment === '..') {
      throw new Error(`Unsafe tar entry path traversal: ${rawPath}`);
    }
    if (segment.includes(':')) {
      throw new Error(`Unsafe tar entry path segment: ${rawPath}`);
    }
  }
  return segments;
}

function resolveContainedPath(rootDir: string, relativePath: string): string {
  const segments = validateAndSplitTarPath(relativePath, false);
  if (!segments) {
    throw new Error(`Invalid relative path: ${relativePath}`);
  }
  const resolvedRoot = path.resolve(rootDir);
  const resolvedTarget = path.resolve(resolvedRoot, ...segments);
  const rel = path.relative(resolvedRoot, resolvedTarget);
  if (rel === '' || rel.startsWith('..') || path.isAbsolute(rel)) {
    throw new Error(`Path escapes target directory: ${relativePath}`);
  }
  return resolvedTarget;
}

function parseTarArchive(tarBuffer: Buffer, maxExtractedBytes: number): ParsedTarEntry[] {
  if (tarBuffer.byteLength === 0 || tarBuffer.byteLength % TAR_BLOCK_SIZE !== 0) {
    throw new Error('Invalid or truncated tar archive');
  }

  const entries: ParsedTarEntry[] = [];
  let globalPax: Record<string, string> = {};
  let nextPax: Record<string, string> | null = null;
  let nextGnuLongName: string | null = null;
  let totalExtractedBytes = 0;
  let offset = 0;

  while (offset + TAR_BLOCK_SIZE <= tarBuffer.byteLength) {
    if (isZeroBlock(tarBuffer, offset)) {
      break;
    }

    verifyTarChecksum(tarBuffer, offset);

    const rawName = readNullTerminatedString(tarBuffer, offset, 100);
    const headerSize = parseTarNumber(tarBuffer, offset + 124, 12);
    const typeByte = tarBuffer[offset + 156]!;
    const typeflag = typeByte === 0 ? '0' : String.fromCharCode(typeByte);
    const magic = tarBuffer.subarray(offset + 257, offset + 263).toString('ascii');
    const prefix =
      magic === 'ustar\0' || magic === 'ustar '
        ? readNullTerminatedString(tarBuffer, offset + 345, 155)
        : '';

    const dataStart = offset + TAR_BLOCK_SIZE;
    let entrySize = headerSize;

    const mergedPax =
      typeflag !== 'x' && typeflag !== 'g' && typeflag !== 'L'
        ? { ...globalPax, ...(nextPax ?? {}) }
        : {};

    if (mergedPax.size !== undefined) {
      if (!/^\d+$/.test(mergedPax.size)) {
        throw new Error('Invalid PAX size attribute');
      }
      entrySize = Number.parseInt(mergedPax.size, 10);
      if (!Number.isSafeInteger(entrySize) || entrySize < 0) {
        throw new Error('PAX size overflow');
      }
    }

    const dataEnd = dataStart + entrySize;
    if (dataEnd > tarBuffer.byteLength) {
      throw new Error('Truncated tar entry payload');
    }
    const paddedSize = Math.ceil(entrySize / TAR_BLOCK_SIZE) * TAR_BLOCK_SIZE;
    const nextOffset = dataStart + paddedSize;
    if (nextOffset > tarBuffer.byteLength) {
      throw new Error('Truncated tar entry padding');
    }

    const payload = tarBuffer.subarray(dataStart, dataEnd);

    if (typeflag === 'x') {
      nextPax = parsePaxRecords(payload);
      offset = nextOffset;
      continue;
    }
    if (typeflag === 'g') {
      globalPax = { ...globalPax, ...parsePaxRecords(payload) };
      offset = nextOffset;
      continue;
    }
    if (typeflag === 'L') {
      nextGnuLongName = readNullTerminatedString(payload, 0, payload.byteLength);
      offset = nextOffset;
      continue;
    }

    if (typeflag === '1') {
      throw new Error('Hardlink entries are not allowed in game bundles');
    }
    if (typeflag === '2') {
      throw new Error('Symlink entries are not allowed in game bundles');
    }
    if (typeflag !== '0' && typeflag !== '5') {
      throw new Error(`Unsupported tar entry type: "${typeflag}"`);
    }

    if (entries.length >= MAX_TAR_ENTRIES) {
      throw new Error(`Game bundle exceeds maximum entry count (${MAX_TAR_ENTRIES})`);
    }

    const fullPath =
      mergedPax.path ??
      nextGnuLongName ??
      (prefix.length > 0 ? `${prefix}/${rawName}` : rawName);

    nextPax = null;
    nextGnuLongName = null;

    const isDirectory = typeflag === '5';
    const segments = validateAndSplitTarPath(fullPath, isDirectory);

    if (!isDirectory) {
      totalExtractedBytes += entrySize;
      if (totalExtractedBytes > maxExtractedBytes) {
        throw new Error(
          `Game bundle extracted size exceeds limit of ${maxExtractedBytes} bytes`,
        );
      }
    }

    if (segments !== null) {
      entries.push({
        kind: isDirectory ? 'directory' : 'file',
        segments,
        data: isDirectory ? Buffer.alloc(0) : payload,
      });
    }

    offset = nextOffset;
  }

  return entries;
}

function decompressAndParseTarGz(buffer: Buffer, maxExtractedBytes: number): ParsedTarEntry[] {
  if (!Number.isSafeInteger(maxExtractedBytes) || maxExtractedBytes <= 0) {
    throw new Error('maxExtractedBytes must be a positive integer');
  }

  // Allow headroom for 512-byte tar headers and block padding while still capping decompression bombs.
  const maxTarStreamBytes = Math.min(
    maxExtractedBytes * 2 + 64 * 1024,
    GAME_MAX_BUNDLE_BYTES * 2 + 16 * 1024 * 1024,
  );

  let tarBuffer: Buffer;
  try {
    tarBuffer = gunzipSync(buffer, { maxOutputLength: maxTarStreamBytes });
  } catch (error) {
    const code = (error as NodeJS.ErrnoException).code;
    if (code === 'ERR_BUFFER_TOO_LARGE') {
      throw new Error(
        `Game bundle decompressed stream exceeds size limit (${maxExtractedBytes} bytes)`,
      );
    }
    throw new Error(
      `Failed to decompress game bundle: ${error instanceof Error ? error.message : String(error)}`,
    );
  }

  return parseTarArchive(tarBuffer, maxExtractedBytes);
}

async function writeEntriesIntoDirectory(entries: ParsedTarEntry[], rootDir: string): Promise<void> {
  const resolvedRoot = path.resolve(rootDir);
  for (const entry of entries) {
    const targetPath = path.resolve(resolvedRoot, ...entry.segments);
    const rel = path.relative(resolvedRoot, targetPath);
    if (rel === '' || rel.startsWith('..') || path.isAbsolute(rel)) {
      throw new Error(`Tar entry escapes target directory: ${entry.segments.join('/')}`);
    }

    if (entry.kind === 'directory') {
      await fs.mkdir(targetPath, { recursive: true });
    } else {
      await fs.mkdir(path.dirname(targetPath), { recursive: true });
      await fs.writeFile(targetPath, entry.data);
    }
  }
}

export async function extractTarGzSafely(
  buffer: Buffer,
  destDir: string,
  maxExtractedBytes: number = GAME_MAX_BUNDLE_BYTES,
): Promise<void> {
  // Validate the entire archive in memory before touching disk.
  const entries = decompressAndParseTarGz(buffer, maxExtractedBytes);

  const resolvedDest = path.resolve(destDir);
  const parentDir = path.dirname(resolvedDest);
  await fs.mkdir(parentDir, { recursive: true });
  const stagingDir = await fs.mkdtemp(path.join(parentDir, '.bundle-stage-'));

  try {
    await writeEntriesIntoDirectory(entries, stagingDir);
    await fs.rm(resolvedDest, { recursive: true, force: true });
    await fs.rename(stagingDir, resolvedDest);
  } catch (error) {
    await fs.rm(stagingDir, { recursive: true, force: true }).catch(() => {});
    throw error;
  }
}

export async function fetchGameManifest(
  manifestUrl: string,
  options?: FetchGameManifestOptions,
): Promise<FetchGameManifestResult> {
  const headers = new Headers({ Accept: 'application/json' });
  if (options?.etag) {
    headers.set('If-None-Match', options.etag);
  }

  const response = await safeFetch(manifestUrl, {
    method: 'GET',
    headers,
    maxBytes: MANIFEST_MAX_BYTES,
    allowLoopbackDev: options?.allowLoopbackDev,
  });

  if (response.status === 304) {
    await response.body?.cancel();
    return { status: 'not_modified' };
  }

  if (!response.ok) {
    await response.body?.cancel();
    throw new Error(`Failed to fetch game manifest: HTTP ${response.status}`);
  }

  const rawText = await response.text();
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawText);
  } catch {
    throw new Error('Invalid game manifest JSON');
  }

  const validated = validateGameManifest(parsed);
  if (!validated.ok) {
    throw new Error(`Invalid game manifest: ${validated.error}`);
  }

  return {
    status: 'ok',
    manifest: validated.manifest,
    etag: response.headers.get('etag'),
    hash: createHash('sha256').update(rawText).digest('hex'),
    signingKey: readSigningKey(validated.manifest),
  };
}

export async function downloadAndExtractBundle(
  manifest: GameManifest,
  targetDir: string,
  options?: DownloadBundleOptions,
): Promise<void> {
  const maxBytes = options?.maxBytes ?? GAME_MAX_BUNDLE_BYTES;

  const response = await safeFetch(manifest.bundle.url, {
    method: 'GET',
    // Never read more than the manifest announced.
    maxBytes: Math.min(maxBytes, manifest.bundle.sizeBytes),
    allowLoopbackDev: options?.allowLoopbackDev,
    timeoutMs: BUNDLE_DOWNLOAD_TIMEOUT_MS,
  });

  if (!response.ok) {
    await response.body?.cancel();
    throw new Error(`Failed to download game bundle: HTTP ${response.status}`);
  }

  const bundleBuffer = Buffer.from(await response.arrayBuffer());
  if (bundleBuffer.byteLength !== manifest.bundle.sizeBytes) {
    throw new Error(
      `Game bundle size mismatch: expected ${manifest.bundle.sizeBytes} bytes, got ${bundleBuffer.byteLength}`,
    );
  }
  const actualSha256 = createHash('sha256').update(bundleBuffer).digest('hex');
  const expectedSha256 = manifest.bundle.sha256.toLowerCase();

  if (actualSha256 !== expectedSha256) {
    throw new Error(
      `Game bundle SHA-256 mismatch: expected ${expectedSha256}, got ${actualSha256}`,
    );
  }

  // Validate and parse the entire archive before staging to disk.
  const entries = decompressAndParseTarGz(bundleBuffer, maxBytes);

  const resolvedTarget = path.resolve(targetDir);
  const parentDir = path.dirname(resolvedTarget);
  await fs.mkdir(parentDir, { recursive: true });
  const stagingDir = await fs.mkdtemp(path.join(parentDir, '.game-install-'));

  try {
    await writeEntriesIntoDirectory(entries, stagingDir);

    for (const [label, relPath] of [
      ['entry.server', manifest.entry.server],
      ['entry.client', manifest.entry.client],
    ] as const) {
      const fullPath = resolveContainedPath(stagingDir, relPath);
      let stat;
      try {
        stat = await fs.stat(fullPath);
      } catch {
        throw new Error(`Game bundle missing required ${label}: ${relPath}`);
      }
      if (!stat.isFile()) {
        throw new Error(`Game bundle ${label} is not a regular file: ${relPath}`);
      }
    }

    await fs.rm(resolvedTarget, { recursive: true, force: true });
    await fs.rename(stagingDir, resolvedTarget);
  } catch (error) {
    await fs.rm(stagingDir, { recursive: true, force: true }).catch(() => {});
    throw error;
  }
}
