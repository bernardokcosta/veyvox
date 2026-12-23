import type { FastifyInstance } from 'fastify';
import { Server as TusServer } from '@tus/server';
import { FileStore } from '@tus/file-store';
import { config } from '../config.js';
import { getDb, schema } from '../db/index.js';
import { generateSnowflake } from '../utils/snowflake.js';
import { verifyAccessToken, AuthError, tokenFromAuthHeader } from '../utils/auth.js';
import {
  parseUploadMetadata,
  extractExtension,
  buildTusMetadata,
  isOwnerOfUpload,
  type UploadMetadata,
} from '../utils/tusHooks.js';
import {
  generateThumbnail,
  isResizableImage,
  probeImageDimensions,
  probeMediaMeta,
  generateVideoThumbnail,
  thumbFilename,
} from '../utils/thumbnail.js';
import { classifyVideoPlayable } from '../utils/mediaPlayable.js';
import { stripJpegFileMetadata } from '../utils/jpegMetadata.js';
import { eq } from 'drizzle-orm';
import type { Attachment } from '@veyvox/shared';
import fs from 'node:fs';
import path from 'node:path';
import { createFixedWindowLimit } from '../utils/fixedWindowLimit.js';
import { errorBody } from '../utils/httpErrors.js';

function uploadRateLimit(retryAfterMs: number) {
  const retryAfter = Math.max(1, Math.ceil(retryAfterMs / 1000));
  return { status_code: 429, retryAfter,
    body: JSON.stringify({ ...errorBody(429, 'rate_limited'), retryAfter, rateLimitScope: 'resource' }) };
}

// ─── Derive mimetype from metadata filename, falling back to octet-stream ───
const EXT_MIMETYPES: Record<string, string> = {
  '.webp': 'image/webp', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg',
  '.png': 'image/png', '.gif': 'image/gif', '.svg': 'image/svg+xml',
  '.avif': 'image/avif', '.tiff': 'image/tiff', '.bmp': 'image/bmp',
  '.ico': 'image/x-icon',
  '.mp4': 'video/mp4', '.webm': 'video/webm', '.mov': 'video/quicktime',
  '.mp3': 'audio/mpeg', '.ogg': 'audio/ogg', '.wav': 'audio/wav',
  '.flac': 'audio/flac', '.aac': 'audio/aac', '.opus': 'audio/opus',
  '.pdf': 'application/pdf',
};

function mimetypeFromFilename(originalName: string): string {
  const ext = path.extname(originalName).toLowerCase();
  return EXT_MIMETYPES[ext] ?? 'application/octet-stream';
}

// ─── Request-scoped userId for tus hooks ────────────────────────────────────
// @tus/server 2.x hands hooks a Web `Request` (srvx), and the same object
// flows through onIncomingRequest → onUploadCreate → onUploadFinish within
// one HTTP request. The authenticated userId travels in this WeakMap rather
// than as an expando on the foreign Request object.
const requestUserIds = new WeakMap<object, string>();

export async function filesRoutes(app: FastifyInstance): Promise<void> {
  // Ensure tus staging directory exists
  fs.mkdirSync(config.tusUploadDir, { recursive: true });
  const creates = createFixedWindowLimit({ max: 30, windowMs: 60_000 });
  const patches = createFixedWindowLimit({ max: 1000, windowMs: 60_000 });

  const tusServer = new TusServer({
    path: '/api/files',
    datastore: new FileStore({
      directory: config.tusUploadDir,
      expirationPeriodInMilliseconds: config.tusExpirationMs,
    }),
    // The Location header is a path, never an absolute URL. An absolute one has
    // to be assembled from Host / X-Forwarded-Host, which is whatever the
    // fronting proxy chose to send: nginx's `$host` drops the port, so an
    // instance published on a custom port got a Location pointing at a port the
    // client never used (#44). tus-js-client resolves a relative Location
    // against the endpoint it uploaded to, which is the one origin guaranteed
    // to be right.
    relativeLocation: true,
    disableTerminationForFinishedUploads: true,
    exposedHeaders: ['Location', 'Tus-Resumable', 'Tus-Version', 'Tus-Extension', 'Tus-Max-Size',
      'Tus-Checksum-Algorithm', 'Upload-Offset', 'Upload-Length', 'Upload-Metadata', 'Upload-Expires', 'Retry-After'],
    onResponseError(req, error) {
      if ('retryAfter' in error && typeof error.retryAfter === 'number') {
        // @tus/server's hook maps status/body only; NodeRequest exposes its
        // response for Node transport headers. The JSON body is the fallback.
        const request = req as Request & { runtime?: { node?: { res?: { setHeader(name: string, value: number): unknown } } } };
        request.runtime?.node?.res?.setHeader('Retry-After', error.retryAfter);
      }
      return undefined;
    },

    // ── Auth: verify JWT on every incoming request ─────────────────────────
    async onIncomingRequest(req, uploadId) {
      const token = tokenFromAuthHeader(req.headers.get('authorization') ?? undefined);
      if (token === null) {
        throw { status_code: 401, body: 'Missing or invalid authorization header' };
      }
      let identity: Awaited<ReturnType<typeof verifyAccessToken>>;
      try {
        identity = await verifyAccessToken(token);
      } catch (err) {
        if (err instanceof AuthError) {
          throw { status_code: err.statusCode, body: err.message };
        }
        throw { status_code: 401, body: 'Invalid or expired token' };
      }
      const userId = identity.userId;

      // Attach userId for downstream hooks (same Request object flows through
      // onUploadCreate / onUploadFinish within one HTTP request).
      requestUserIds.set(req, userId);

      // Ownership guard for any method that targets a specific upload by id.
      // PATCH/HEAD/DELETE/GET all leak or modify state otherwise:
      //  - DELETE: any authed user could cancel any upload
      //  - HEAD:   leaks Upload-Metadata (userId, snowflakeId, originalName)
      //  - GET:    streams partial file contents during the .tus staging window
      //  - PATCH:  writes bytes into someone else's upload
      const guarded = req.method === 'PATCH' || req.method === 'HEAD'
        || req.method === 'DELETE' || req.method === 'GET';
      if (guarded && uploadId) {
        // PATCH-specific slowloris/rate defense (per-user, see comment above).
        if (req.method === 'PATCH') {
          const wait = patches.consumeAll([userId]);
          if (wait > 0) throw uploadRateLimit(wait);
        }

        let upload;
        try {
          upload = await tusServer.datastore.getUpload(uploadId);
        } catch (err: unknown) {
          // Let tus format 404 / 410 errors with status_code; let other
          // errors propagate so the caller sees the underlying failure.
          if (err !== null && typeof err === 'object' && 'status_code' in err) {
            throw err;
          }
          throw err;
        }
        if (!isOwnerOfUpload(upload.metadata as UploadMetadata, userId)) {
          throw { status_code: 403, body: 'Forbidden: you do not own this upload' };
        }
      }
    },

    // ── Upload create: assign snowflake + validate size + store userId ─────
    async onUploadCreate(req, upload) {
      const userId = requestUserIds.get(req);
      if (!userId) {
        throw { status_code: 401, body: 'Missing or invalid authorization header' };
      }

      // Per-user create rate limit
      const wait = creates.consumeAll([userId]);
      if (wait > 0) throw uploadRateLimit(wait);

      // Read dynamic upload limit from instance_settings, fall back to config
      const db = getDb();
      const settings = db
        .select({ maxUploadSizeBytes: schema.instanceSettings.maxUploadSizeBytes })
        .from(schema.instanceSettings)
        .where(eq(schema.instanceSettings.id, 1))
        .get();
      const maxSize = settings?.maxUploadSizeBytes ?? config.maxUploadSize;

      if (upload.size !== undefined && upload.size > maxSize) {
        throw { status_code: 413, body: 'File too large' };
      }

      // Extract originalName from existing metadata (decoded by tus already)
      const rawMetaHeader = req.headers.get('upload-metadata') ?? undefined;
      const parsedMeta = parseUploadMetadata(rawMetaHeader ?? null);
      const originalName = parsedMeta.originalName ?? parsedMeta.filename;
      if (!originalName || !originalName.trim()) {
        throw {
          status_code: 400,
          body: 'Upload-Metadata missing required field: filename',
        };
      }

      // Assign snowflake and embed userId into tus metadata
      const snowflakeId = generateSnowflake();
      const augmented = buildTusMetadata({ snowflakeId, userId, originalName });

      // tus's metadata type is Record<string, string | null>. buildTusMetadata
      // returns UploadMetadata with optional fields; we filter undefined to
      // satisfy that constraint (all three fields are guaranteed strings here
      // since we just constructed them above).
      const mergedMetadata: Record<string, string | null> = {};
      for (const [k, v] of Object.entries({ ...upload.metadata, ...augmented })) {
        if (v !== undefined) mergedMetadata[k] = v;
      }

      return { metadata: mergedMetadata };
    },

    // ── Upload finish: media-process FIRST, then rename as commit point,
    //    then INSERT. Rename is the atomicity barrier — if anything before
    //    rename throws, the file stays in .tus/ where the tus expiration
    //    sweep + cleanupStorage will eventually reap it. If INSERT throws
    //    after rename, we best-effort delete the renamed file (and the
    //    unlinked-attachment janitor would catch any survivors).
    async onUploadFinish(req, upload) {
      const requestUserId = requestUserIds.get(req);
      const meta = upload.metadata ?? {};

      const snowflakeId = meta.snowflakeId ?? null;
      const storedUserId = meta.userId ?? null;
      const originalName = meta.originalName ?? 'upload';

      // Defense in depth: re-verify ownership
      if (!requestUserId || !snowflakeId || !storedUserId || storedUserId !== requestUserId) {
        throw { status_code: 403, body: 'Forbidden: ownership mismatch' };
      }

      const ext = extractExtension(originalName);
      const filename = `${snowflakeId}${ext}`;
      const srcPath = path.join(config.tusUploadDir, upload.id);
      const dstPath = path.join(config.uploadDir, filename);

      // Ensure upload dir exists (may differ from tus staging dir) — needed
      // before media processing because thumbnails are written there.
      fs.mkdirSync(config.uploadDir, { recursive: true });

      const mimetype = mimetypeFromFilename(originalName);

      // ── Media processing (on the still-staging file in .tus/) ────────────
      // Wrapped defensively: any failure here must not abort the upload —
      // we still want the file to land and get an attachments row, just
      // without thumb/dimensions/duration metadata.
      let stagedThumbName: string | null = null;
      let width: number | null = null;
      let height: number | null = null;
      let duration: number | null = null;
      // Tri-state web-playability for video (null = unknown/optimistic). Lets
      // the client render a download fallback for codecs the browser can't
      // decode (e.g. HEVC .mov) instead of a dead <video> stuck at 0:00.
      let playable: boolean | null = null;
      // Privacy: drop a JPEG's EXIF (GPS, capture time, device) before
      // anything reads or serves it. Lossless and non-fatal; the Orientation
      // tag is kept so the photo still displays upright. See jpegMetadata.ts.
      if (mimetype === 'image/jpeg') {
        await stripJpegFileMetadata(srcPath);
      }
      try {
        if (isResizableImage(mimetype)) {
          stagedThumbName = await generateThumbnail(srcPath, mimetype, config.uploadDir);
          const dims = await probeImageDimensions(srcPath);
          if (dims) {
            width = dims.width;
            height = dims.height;
          }
        } else if (mimetype.startsWith('video/')) {
          const videoThumb = await generateVideoThumbnail(srcPath, config.uploadDir);
          if (videoThumb) {
            stagedThumbName = videoThumb.thumbnailFilename;
            width = videoThumb.width;
            height = videoThumb.height;
          }
          const mediaMeta = await probeMediaMeta(srcPath, mimetype);
          if (mediaMeta) {
            duration = mediaMeta.duration ?? null;
            if (width === null && mediaMeta.width) width = mediaMeta.width;
            if (height === null && mediaMeta.height) height = mediaMeta.height;
            playable = classifyVideoPlayable(mimetype, mediaMeta.codec);
          }
        } else if (mimetype.startsWith('audio/')) {
          const mediaMeta = await probeMediaMeta(srcPath, mimetype);
          if (mediaMeta?.duration) duration = mediaMeta.duration;
        }
      } catch (err) {
        console.error('[files] Media processing failed (non-fatal):', err);
        // Reset to a clean baseline; if a partial thumb was written we
        // attempt to clean it up below.
        if (stagedThumbName) {
          try {
            fs.unlinkSync(path.join(config.uploadDir, stagedThumbName));
          } catch { /* ignore */ }
          stagedThumbName = null;
        }
        width = null; height = null; duration = null; playable = null;
      }

      // ── Commit point: rename .tus/<id> → uploads/<snowflakeId><ext> ──────
      // After this succeeds we own a permanent file. If anything below
      // throws we must delete it (or the unlinked-attachment janitor will).
      fs.renameSync(srcPath, dstPath);

      // The thumb generators name their output `<basename(srcPath)>_thumb.webp`
      // — i.e. `<uploadId>_thumb.webp`. Rename it to the canonical
      // `<snowflakeId>_thumb.webp` so storageJanitor's reference set matches.
      let thumbnailFilename: string | null = null;
      if (stagedThumbName) {
        const stagedThumbPath = path.join(config.uploadDir, stagedThumbName);
        const finalThumbName = thumbFilename(filename);
        const finalThumbPath = path.join(config.uploadDir, finalThumbName);
        try {
          fs.renameSync(stagedThumbPath, finalThumbPath);
          thumbnailFilename = finalThumbName;
        } catch (err) {
          console.error('[files] Thumbnail rename failed (non-fatal):', err);
          try { fs.unlinkSync(stagedThumbPath); } catch { /* ignore */ }
          thumbnailFilename = null;
        }
      }

      // Best-effort: delete tus .json sidecar
      const sidecarPath = `${srcPath}.json`;
      if (fs.existsSync(sidecarPath)) {
        try { fs.unlinkSync(sidecarPath); } catch { /* ignore */ }
      }

      // The committed file's own size, not the declared Upload-Length: the
      // metadata strip above can make a JPEG smaller than what was uploaded.
      const size = fs.statSync(dstPath).size;
      const now = Date.now();

      // ── Insert attachments row ───────────────────────────────────────────
      try {
        const db = getDb();
        db.insert(schema.attachments).values({
          id: snowflakeId,
          uploaderId: storedUserId,
          messageId: null,
          dmMessageId: null,
          filename,
          originalName,
          mimetype,
          size,
          thumbnailFilename,
          width,
          height,
          duration,
          playable,
          createdAt: now,
        }).run();
      } catch (err) {
        // INSERT failed after the rename succeeded — best-effort delete the
        // committed file + thumbnail so we don't leak an orphan. The
        // storageJanitor unlinked-attachment sweep would also catch it
        // eventually, but this keeps the failure window small.
        try { fs.unlinkSync(dstPath); } catch { /* ignore */ }
        if (thumbnailFilename) {
          try { fs.unlinkSync(path.join(config.uploadDir, thumbnailFilename)); } catch { /* ignore */ }
        }
        throw err;
      }

      const attachment: Attachment = {
        id: snowflakeId,
        messageId: '',
        filename,
        originalName,
        mimetype,
        size,
        thumbnailFilename: thumbnailFilename ?? undefined,
        width: width ?? undefined,
        height: height ?? undefined,
        duration: duration ?? undefined,
        playable,
        createdAt: now,
      };

      return {
        status_code: 200,
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(attachment),
      };
    },
  });

  // Register the content-type parser that tus requires
  app.addContentTypeParser(
    'application/offset+octet-stream',
    (_request, _payload, done) => done(null),
  );

  // Delegate all /api/files and /api/files/* requests to tus.
  // reply.hijack() tells Fastify the response is being managed externally —
  // prevents lifecycle races (double-send, reply timing) under load.
  app.all('/api/files', (request, reply) => {
    reply.hijack();
    tusServer.handle(request.raw, reply.raw);
  });
  app.all('/api/files/*', (request, reply) => {
    reply.hijack();
    tusServer.handle(request.raw, reply.raw);
  });
}
