import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Fastify, { type FastifyInstance } from 'fastify';
import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import { eq } from 'drizzle-orm';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as schema from '../db/schema.js';
import { setWorkerId } from '../utils/snowflake.js';

setWorkerId(4);
let sqlite: Database.Database;
let testDb: ReturnType<typeof drizzle<typeof schema>>;
let app: FastifyInstance;
vi.mock('../db/index.js', () => ({ getDb: () => testDb, getRawDb: () => sqlite, schema }));
const sendToAll = vi.fn();
vi.mock('../ws/handler.js', () => ({ connectionManager: { sendToAll } }));
vi.mock('../utils/auth.js', () => ({
  authenticate: async (req: { userId?: string }) => { req.userId = 'admin-1'; },
  requireAdmin: async () => {},
}));

beforeEach(async () => {
  sendToAll.mockReset();
  sqlite = new Database(':memory:'); sqlite.pragma('foreign_keys = ON');
  const dir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../drizzle');
  for (const file of fs.readdirSync(dir).filter(f => f.endsWith('.sql')).sort()) {
    for (const sql of fs.readFileSync(path.join(dir, file), 'utf8').split(/-->\s*statement-breakpoint/)) if (sql.trim()) sqlite.exec(sql);
  }
  testDb = drizzle(sqlite, { schema });
  testDb.insert(schema.instanceSettings).values({ id: 1, updatedAt: 1 }).run();
  testDb.insert(schema.users).values({ id: 'admin-1', username: 'admin', passwordHash: 'x', isAdmin: 1, createdAt: 1 }).run();
  app = Fastify(); const { settingsRoutes } = await import('./settings.js'); await app.register(settingsRoutes);
});
afterEach(async () => { await app.close(); sqlite.close(); });
function setSettings(values: Partial<typeof schema.instanceSettings.$inferInsert>) {
  testDb.update(schema.instanceSettings).set(values).where(eq(schema.instanceSettings.id, 1)).run();
}
function readSettings() { return testDb.select().from(schema.instanceSettings).where(eq(schema.instanceSettings.id, 1)).get(); }

describe('only native settings remain', () => {
  it('omits every retired setting instead of advertising a disabled federation mode', async () => {
    const result = await app.inject('/api/settings/instance'); expect(result.statusCode).toBe(200);
    for (const field of ['federatedRegistrationOpen', 'federationRelayEnabled', 'federationRelayTtlDays', 'defaultAutoRotateIntervalDays', 'autoAcceptPeering']) expect(result.json()).not.toHaveProperty(field);
  });
  it('obsolete settings extras cannot write retired columns or change native gates', async () => {
    const result = await app.inject({ method: 'PATCH', url: '/api/settings/instance', payload: { instanceName: 'Native title', federatedRegistrationOpen: 'yes', federationRelayEnabled: true, federationRelayTtlDays: 0, defaultAutoRotateIntervalDays: 0, autoAcceptPeering: true } });
    expect(result.statusCode).toBe(200); expect(result.json()).toMatchObject({ instanceName: 'Native title', registrationOpen: true, spaceCreationOpen: true });
    expect(readSettings()).not.toHaveProperty('federationRelayEnabled');
  });
});

describe('spaceCreationOpen settings and broadcast', () => {
  it('defaults to true and reads the stored false value', async () => {
    expect((await app.inject('/api/settings/instance')).json().spaceCreationOpen).toBe(true);
    setSettings({ spaceCreationOpen: 0 });
    expect((await app.inject('/api/settings/instance')).json().spaceCreationOpen).toBe(false);
  });
  it.each([false, true])('persists %s through PATCH and broadcasts instance_settings_updated', async value => {
    setSettings({ spaceCreationOpen: value ? 0 : 1 });
    const res = await app.inject({ method: 'PATCH', url: '/api/settings/instance', payload: { spaceCreationOpen: value } });
    expect(res.statusCode).toBe(200);
    expect(res.json().spaceCreationOpen).toBe(value);
    expect(readSettings()?.spaceCreationOpen).toBe(value ? 1 : 0);
    expect(sendToAll).toHaveBeenCalledWith({ type: 'instance_settings_updated', spaceCreationOpen: value });
  });
  it('keeps a stored false when a partial PATCH omits it without broadcasting', async () => {
    setSettings({ spaceCreationOpen: 0 });
    const res = await app.inject({ method: 'PATCH', url: '/api/settings/instance', payload: { instanceName: 'NewName' } });
    expect(res.statusCode).toBe(200);
    expect(res.json()).toMatchObject({ instanceName: 'NewName', spaceCreationOpen: false });
    expect(readSettings()?.spaceCreationOpen).toBe(0);
    expect(sendToAll).not.toHaveBeenCalled();
  });
});

describe('GIF provider keys', () => {
  const patch = (payload: Record<string, unknown>) => app.inject({ method: 'PATCH', url: '/api/settings/instance', payload });
  it.each([
    ['gifApiKey', 'gifEnabled', 'giphyApiKey'],
    ['giphyApiKey', 'giphyEnabled', 'gifApiKey'],
  ] as const)('saves, masks, keeps and clears %s without touching the other key', async (field, flag, other) => {
    setSettings({ [other]: 'other-key-9999' });
    const saved = await patch({ [field]: '  secret-key-1234 ' });
    expect(saved.json()).toMatchObject({ [field]: '****1234', [flag]: true });
    expect(saved.body).not.toContain('secret-key');
    expect(readSettings()?.[field]).toBe('secret-key-1234');
    await patch({ [field]: '****1234' });
    expect(readSettings()?.[field]).toBe('secret-key-1234');
    const cleared = await patch({ [field]: '' });
    expect(cleared.json()).toMatchObject({ [flag]: false });
    expect(readSettings()).toMatchObject({ [field]: null, [other]: 'other-key-9999' });
  });
});

describe('retained settings error contracts', () => {
  it.each([
    ['streaming', { maxBitrateKbps: 10 }, 'streaming_max_bitrate_out_of_range', { min: 500, max: 1000000 }],
    ['streaming', { minBitrateKbps: 5000, maxBitrateKbps: 5000 }, 'streaming_min_bitrate_not_below_max', undefined],
    ['streaming', { bitrateMatrixOverrides: { bogus: 100 } }, 'streaming_bitrate_matrix_key_invalid', { key: 'bogus' }],
    ['instance', { instanceName: 'x'.repeat(33) }, 'instance_name_length', { min: 1, max: 32 }],
    ['instance', { spaceCreationOpen: 'no' }, 'field_not_boolean', { field: 'spaceCreationOpen' }],
  ] as const)('rejects %s input with %s', async (route, payload, code, details) => {
    const before = readSettings();
    const res = await app.inject({ method: 'PATCH', url: `/api/settings/${route}`, payload });
    expect(res.statusCode).toBe(400); expect(res.json().code).toBe(code);
    if (details) expect(res.json().details).toEqual(details);
    if (code === 'streaming_max_bitrate_out_of_range') expect(res.json().error).toBe('maxBitrateKbps must be between 500 and 1000000');
    if (code === 'field_not_boolean' && details && 'field' in details) expect(res.json().error).toContain(String(details.field));
    expect(readSettings()).toEqual(before);
  });
  it('names offending resolutions and retains the allowed native value', async () => {
    const res = await app.inject({ method: 'PATCH', url: '/api/settings/streaming', payload: { allowedResolutions: [999, 720] } });
    expect(res.statusCode).toBe(400); expect(res.json().code).toBe('streaming_resolutions_invalid');
    expect(res.json().details.invalid).toBe('999'); expect(res.json().details.allowed).toMatch(/native/);
  });
});

const retiredFields = ['discoveryEnabled', 'directoryEnabled', 'directoryBrowseEnabled', 'directoryConfigured', 'directoryAvailable',
  'directoryDirty', 'directoryLastPingAt', 'directoryLastError', 'directoryListedSpaceCount', 'supportCardEnabled'];
describe('retired settings have no persistence mappings', () => {
  it.each(['instance', 'streaming'])('omits retired fields from GET /settings/%s', async route => {
    const before = readSettings(); const res = await app.inject(`/api/settings/${route}`);
    expect(res.statusCode).toBe(200); for (const key of retiredFields) expect(res.json()).not.toHaveProperty(key);
    expect(readSettings()).toEqual(before);
  });
  it.each(['instance', 'streaming'])('ignores every legacy key and preserves data on PATCH /settings/%s', async route => {
    const before = readSettings();
    const payload = Object.fromEntries(retiredFields.map(key => [key, { ignored: 'not a boolean' }]));
    const res = await app.inject({ method: 'PATCH', url: `/api/settings/${route}`, payload });
    expect(res.statusCode).toBe(200); for (const key of retiredFields) expect(res.json()).not.toHaveProperty(key);
    const after = readSettings(); expect(after).toEqual({ ...before, updatedAt: after?.updatedAt });
  });
  it('keeps ordinary instance and streaming edits independent of all retired flags', async () => {
    const before = readSettings();
    const res = await app.inject({ method: 'PATCH', url: '/api/settings/instance', payload: { instanceName: 'Renamed', federatedRegistrationOpen: false } });
    expect(res.statusCode).toBe(200); expect(res.json()).toMatchObject({ instanceName: 'Renamed' });
    expect(res.json()).not.toHaveProperty('federatedRegistrationOpen');
    const stream = await app.inject({ method: 'PATCH', url: '/api/settings/streaming', payload: { maxFramerate: 30 } });
    expect(stream.statusCode).toBe(200); expect(stream.json().maxFramerate).toBe(30);
    expect(readSettings()).toEqual({ ...before, instanceName: 'Renamed', maxFramerate: 30, updatedAt: readSettings()?.updatedAt });
  });
});

describe('camera streaming limits', () => {
  it('ships the fixed preset by default on GET', async () => {
    const res = await app.inject({ method: 'GET', url: '/api/settings/streaming' });
    expect(res.statusCode).toBe(200);
    expect(res.json().camera).toEqual({
      mode: 'fixed',
      defaultResolution: 720,
      defaultFramerate: 30,
      defaultBitrateKbps: 2000,
      allowedResolutions: [540, 720, 1080],
      allowedFramerates: [30, 60],
      minBitrateKbps: 300,
      maxBitrateKbps: 4000,
      allowCustomBitrate: true,
    });
  });

  it('round-trips a user-choice policy and clamps nothing silently', async () => {
    const res = await app.inject({
      method: 'PATCH',
      url: '/api/settings/streaming',
      payload: {
        camera: {
          mode: 'user-choice',
          defaultResolution: 1080,
          defaultFramerate: 60,
          defaultBitrateKbps: 3000,
          allowedResolutions: [720, 1080],
          allowedFramerates: [30, 60],
          minBitrateKbps: 500,
          maxBitrateKbps: 6000,
          allowCustomBitrate: false,
        },
      },
    });
    expect(res.statusCode).toBe(200);
    expect(res.json().camera).toMatchObject({
      mode: 'user-choice',
      defaultResolution: 1080,
      defaultFramerate: 60,
      defaultBitrateKbps: 3000,
      allowedResolutions: [720, 1080],
      allowCustomBitrate: false,
    });

    const again = await app.inject({ method: 'GET', url: '/api/settings/streaming' });
    expect(again.json().camera.defaultBitrateKbps).toBe(3000);
  });

  it('accepts a partial camera patch and keeps the other fields', async () => {
    const res = await app.inject({
      method: 'PATCH',
      url: '/api/settings/streaming',
      payload: { camera: { mode: 'user-choice' } },
    });
    expect(res.statusCode).toBe(200);
    expect(res.json().camera.mode).toBe('user-choice');
    expect(res.json().camera.defaultResolution).toBe(720);
  });

  it('rejects an unknown mode with camera_mode_invalid', async () => {
    const res = await app.inject({
      method: 'PATCH',
      url: '/api/settings/streaming',
      payload: { camera: { mode: 'anything' } },
    });
    expect(res.statusCode).toBe(400);
    expect(res.json().code).toBe('camera_mode_invalid');
  });

  it('refuses a default resolution outside the allowlist', async () => {
    const res = await app.inject({
      method: 'PATCH',
      url: '/api/settings/streaming',
      payload: {
        camera: { allowedResolutions: [540, 720], defaultResolution: 1080 },
      },
    });
    expect(res.statusCode).toBe(400);
    expect(res.json()).toMatchObject({ code: 'camera_default_not_allowed', details: { field: 'resolution' } });
  });

  it('refuses a default bitrate outside the range', async () => {
    const res = await app.inject({
      method: 'PATCH',
      url: '/api/settings/streaming',
      payload: { camera: { defaultBitrateKbps: 9000 } },
    });
    expect(res.statusCode).toBe(400);
    expect(res.json().code).toBe('camera_bitrate_out_of_range');
  });

  it('refuses an empty resolution allowlist', async () => {
    const res = await app.inject({
      method: 'PATCH',
      url: '/api/settings/streaming',
      payload: { camera: { allowedResolutions: [] } },
    });
    expect(res.statusCode).toBe(400);
    expect(res.json().code).toBe('camera_resolutions_invalid');
  });
});
