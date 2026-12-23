import { createECDH, randomBytes } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import Fastify from 'fastify';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DmMessageWithUser, MessageWithUser, PushPayload } from '@veyvox/shared';
import { PermissionBits } from '@veyvox/shared/src/permissions.js';
import * as schema from '../db/schema.js';

const MIGRATIONS_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../drizzle');

let sqlite: Database.Database;
let db: ReturnType<typeof drizzle<typeof schema>>;
/** Who asks, as the routes see it. */
let caller = { userId: 'ana', bot: false };
const SESSION_END = 4_000_000_000;

vi.mock('../db/index.js', () => ({ getDb: () => db, schema }));
vi.mock('dns', () => ({ default: { promises: { lookup: async (host: string) => [{ address: host.startsWith('internal') ? '10.0.0.1' : '93.184.216.34', family: 4 }] } } }));
vi.mock('../utils/auth.js', () => ({
  authenticate: async (request: { userId: string }) => { request.userId = caller.userId; },
  tokenFromAuthHeader: () => (caller.bot ? 'bot' : 'session'),
  verifyJwt: () => ({ userId: caller.userId, username: caller.userId, exp: SESSION_END }),
}));
vi.mock('../utils/botTokens.js', () => ({ isBotTokenString: (token: string) => token === 'bot' }));
/** The real one, noting each payload before it is encrypted. */
vi.mock('web-push', async (importOriginal) => {
  const original = await importOriginal<typeof import('web-push')>();
  return {
    ...original,
    generateRequestDetails: (...args: Parameters<typeof original.generateRequestDetails>) => {
      payloads.push(JSON.parse(String(args[1])) as PushPayload);
      return original.generateRequestDetails(...args);
    },
  };
});
vi.mock('../ws/handler.js', () => ({ connectionManager: {} }));

const { config } = await import('../config.js');
const sender = await import('./sender.js');
const subscriptions = await import('./subscriptions.js');
const triggers = await import('./triggers.js');
const { getOrCreateVapidKeys } = await import('./vapid.js');
const { pushRoutes } = await import('../routes/push.js');

const enablePush = (webPushEnabled: boolean) => { Object.assign(config, { webPushEnabled }); };
const clientKeys = () => {
  const ecdh = createECDH('prime256v1');
  ecdh.generateKeys();
  return { p256dh: ecdh.getPublicKey().toString('base64url'), auth: randomBytes(16).toString('base64url') };
};
const endpointOf = (userId: string, device = '1') => `https://push.example/${userId}/${device}`;
const subscribe = (userId: string, device?: string) =>
  subscriptions.savePushSubscription(userId, { endpoint: endpointOf(userId, device), keys: clientKeys() }, Date.now() + 60_000);

interface Sent { endpoint: string; headers: Record<string, string>; body: Buffer }
let sent: Sent[];
let status: number | Error;
let restore: () => void;
let payloads: PushPayload[];

/** Let the trigger run and the queue empty. */
async function settle(): Promise<void> {
  await new Promise((resolve) => setImmediate(resolve));
  await sender.pushIdle();
}
/** Whom the last trigger reached. */
const reached = () => sent.map(({ endpoint }) => endpoint.split('/')[3]).sort();

beforeEach(() => {
  sqlite = new Database(':memory:');
  for (const file of fs.readdirSync(MIGRATIONS_DIR).filter((f) => f.endsWith('.sql')).sort()) {
    for (const stmt of fs.readFileSync(path.join(MIGRATIONS_DIR, file), 'utf8').split(/-->\s*statement-breakpoint/)) {
      if (stmt.trim()) sqlite.exec(stmt);
    }
  }
  sqlite.pragma('foreign_keys = ON');
  db = drizzle(sqlite, { schema });
  const everyone = String(PermissionBits.VIEW_CHANNEL | PermissionBits.READ_MESSAGE_HISTORY);
  sqlite.exec(`
    INSERT INTO instance_settings (id, updated_at) VALUES (1, 1);
    INSERT INTO users (id, username, display_name, password_hash, created_at) VALUES
      ('ana', 'ana', 'Ana', 'synthetic', 1), ('ben', 'ben', NULL, 'synthetic', 1), ('cleo', 'cleo', 'Cleo', 'synthetic', 1), ('out', 'out', NULL, 'synthetic', 1);
    INSERT INTO spaces (id, name, owner_id, created_at) VALUES ('space', 'Garden', 'ana', 1);
    INSERT INTO roles (id, space_id, name, permissions, created_at) VALUES ('space', 'space', '@everyone', '${everyone}', 1);
    INSERT INTO roles (id, space_id, name, permissions, created_at) VALUES ('crew', 'space', 'Crew', '0', 1);
    INSERT INTO channels (id, space_id, name, type, created_at) VALUES ('chat', 'space', 'chat', 'text', 1);
    INSERT INTO space_members (space_id, user_id, nickname, joined_at) VALUES ('space', 'ana', NULL, 1), ('space', 'ben', 'Benny', 1), ('space', 'cleo', NULL, 1);
    INSERT INTO member_roles (space_id, user_id, role_id) VALUES ('space', 'cleo', 'crew');
    INSERT INTO dm_channels (id, created_at) VALUES ('dm', 1);
    INSERT INTO dm_members (dm_channel_id, user_id) VALUES ('dm', 'ana'), ('dm', 'ben');
  `);
  getOrCreateVapidKeys();
  sent = [];
  payloads = [];
  status = 201;
  caller = { userId: 'ana', bot: false };
  restore = sender.setPushTransport(async (endpoint, headers, body) => {
    sent.push({ endpoint, headers, body });
    if (status instanceof Error) throw status;
    return status;
  });
  for (const user of ['ana', 'ben', 'cleo', 'out']) subscribe(user);
});

afterEach(() => {
  restore();
  vi.restoreAllMocks();
  enablePush(true);
  sqlite.close();
});

const spaceMessage = (content: string | null, extra: Partial<MessageWithUser> = {}) => ({
  id: '1', channelId: 'chat', userId: 'ben', content, type: 'user', embeds: [], attachments: [],
  user: { id: 'ben', username: 'ben', displayName: null }, ...extra,
}) as unknown as MessageWithUser;
const dmMessage = (content: string | null, extra: Partial<DmMessageWithUser> = {}) => ({
  id: '1', dmChannelId: 'dm', userId: 'ana', content, type: 'user', embeds: [], attachments: [],
  user: { id: 'ana', username: 'ana', displayName: 'Ana' }, ...extra,
}) as unknown as DmMessageWithUser;
async function pushSpace(content: string | null, extra?: Partial<MessageWithUser>): Promise<void> {
  sent = [];
  triggers.pushSpaceMessage('space', 'chat', spaceMessage(content, extra));
  await settle();
}

describe('who a space message reaches', () => {
  it('reaches the mentioned member and not the author, the others or people outside the space', async () => {
    await pushSpace('hi <@cleo> <@ben> <@out>');
    expect(reached()).toEqual(['cleo']);
    await pushSpace('nobody in particular');
    expect(reached()).toEqual([]);
  });

  it('reaches a role and everyone only as the message was allowed to mention them', async () => {
    await pushSpace('<@&crew>', { mentionRoleIds: ['crew'] });
    expect(reached()).toEqual(['cleo']);
    await pushSpace('@everyone', { mentionEveryone: true });
    expect(reached()).toEqual(['ana', 'cleo']);
    // A webhook's: the text alone mentions nobody.
    await pushSpace('@everyone <@&crew>', { userId: null as never, mentionRoleIds: [] });
    expect(reached()).toEqual([]);
  });

  it('follows the settings: level, mute and do not disturb', async () => {
    const set = sqlite.prepare("INSERT OR REPLACE INTO notification_settings (user_id, space_id, channel_id, level, muted, updated_at) VALUES (?, 'space', ?, ?, ?, 1)");
    set.run('ana', null, 'all', 0);
    await pushSpace('hello');
    expect(reached()).toEqual(['ana']);
    set.run('ana', 'chat', null, 1);
    await pushSpace('hello <@ana> <@cleo>');
    expect(reached()).toEqual(['cleo']);
    sqlite.exec("UPDATE users SET chosen_status = 'dnd' WHERE id = 'cleo'");
    await pushSpace('hello <@cleo>');
    expect(reached()).toEqual([]);
  });

  it('never reaches a member who cannot read the channel', async () => {
    sqlite.prepare("INSERT INTO channel_overrides (channel_id, target_type, target_id, allow, deny) VALUES ('chat', 'role', 'crew', '0', ?)")
      .run(String(PermissionBits.VIEW_CHANNEL));
    await pushSpace('secret for <@cleo> and <@ana>');
    expect(reached()).toEqual(['ana']);
  });
});

describe('what is pushed', () => {
  it('names the mentions, drops the Markdown and cuts a long text', async () => {
    await pushSpace(`**hey** <@cleo> and <@ben>, <@&crew>: ${'x'.repeat(400)}`, { mentionRoleIds: ['crew'] });
    const payload = payloads[0]!;
    expect(payload).toMatchObject({ kind: 'message', tag: 'msg:chat', channelId: 'chat', spaceId: 'space', authorName: 'Benny', channelName: 'chat', spaceName: 'Garden', sticker: false });
    const text = payload.kind === 'message' ? payload.text : null;
    expect(text).toMatch(/^hey @Cleo and @Benny, @Crew: x+…$/);
    expect(text).toHaveLength(200);
  });

  it('encrypts it: the request holds no word of the message', async () => {
    await pushSpace('hi <@cleo> pineapple');
    const [{ headers, body } = { headers: {}, body: Buffer.alloc(0) }] = sent;
    expect(headers).toMatchObject({ 'Content-Encoding': 'aes128gcm', TTL: '86400', Urgency: 'normal' });
    expect(body.length).toBeGreaterThan(0);
    expect(body.includes('pineapple')).toBe(false);
    expect(JSON.stringify(headers)).not.toContain('chat');
  });

  it('pushes a direct message to the other member, and no system line', async () => {
    triggers.pushDmMessage('dm', dmMessage('hello'));
    await settle();
    expect(reached()).toEqual(['ben']);
    expect(payloads[0]).toMatchObject({ kind: 'message', spaceId: null, authorName: 'Ana', channelName: null, text: 'hello' });
    triggers.pushDmMessage('dm', dmMessage('{}', { type: 'system' }));
    await settle();
    expect(sent).toHaveLength(1);
  });

  it('pushes a ring for as long as it lasts, then the missed call in its place', async () => {
    triggers.pushIncomingCall('dm', 'ana');
    await settle();
    triggers.pushMissedCall('dm', 'ana', new Set());
    triggers.pushMissedCall('dm', 'ana', new Set(['ben']));
    await settle();
    expect(payloads).toEqual([
      { v: 1, kind: 'incoming_call', tag: 'call:dm', channelId: 'dm', callerName: 'Ana' },
      { v: 1, kind: 'missed_call', tag: 'call:dm', channelId: 'dm', callerName: 'Ana' },
    ]);
    expect(Number(sent[0]!.headers.TTL)).toBeLessThanOrEqual(60);
    expect(sent[0]!.headers.Topic).toBe(sent[1]!.headers.Topic);
  });

  it('pushes a friend request', async () => {
    triggers.pushFriendRequest('ben', { id: 'ana', username: 'ana', displayName: 'Ana' });
    await settle();
    expect(payloads).toEqual([{ v: 1, kind: 'friend_request', tag: 'friend:ana', fromName: 'Ana' }]);
  });
});

describe('subscriptions', () => {
  it('moves an endpoint to the account that registers it, and never pushes to the previous one', async () => {
    subscriptions.savePushSubscription('ana', { endpoint: endpointOf('ben'), keys: clientKeys() }, Date.now() + 60_000);
    triggers.pushDmMessage('dm', dmMessage('hello'));
    await settle();
    expect(sent).toEqual([]);
  });

  it('keeps a bounded number for one account, the newest', () => {
    for (let i = 0; i < subscriptions.MAX_PUSH_SUBSCRIPTIONS_PER_USER + 3; i++) subscribe('ana', `d${i}`);
    const kept = subscriptions.pushSubscriptionsOf(['ana']).map((row) => row.endpoint);
    expect(kept).toHaveLength(subscriptions.MAX_PUSH_SUBSCRIPTIONS_PER_USER);
    expect(kept).toContain(endpointOf('ana', `d${subscriptions.MAX_PUSH_SUBSCRIPTIONS_PER_USER + 2}`));
    expect(kept).not.toContain(endpointOf('ana'));
  });

  it('forgets an endpoint that is gone, and pauses one that fails', async () => {
    status = 410;
    await pushSpace('<@cleo>');
    expect(subscriptions.pushSubscriptionsOf(['cleo'])).toEqual([]);
    subscribe('cleo');
    status = new Error('refused');
    await pushSpace('<@cleo>');
    expect(sent).toHaveLength(1);
    await pushSpace('<@cleo>');
    expect(sent).toHaveLength(0);
    expect(subscriptions.pushSubscriptionsOf(['cleo'])).toHaveLength(1);
  });

  it('stops when the session that registered it ends', async () => {
    sqlite.exec(`UPDATE push_subscriptions SET expires_at = ${Date.now() - 1}`);
    await pushSpace('<@cleo>');
    expect(sent).toEqual([]);
  });

  it('sends nothing with push turned off', async () => {
    enablePush(false);
    await pushSpace('<@cleo>');
    expect(sent).toEqual([]);
  });
});

describe('routes', () => {
  async function request(method: 'GET' | 'PUT' | 'DELETE', url: string, payload?: object) {
    const app = Fastify();
    await app.register(pushRoutes);
    const response = await app.inject({ method, url, ...(payload ? { payload } : {}) });
    await app.close();
    return response;
  }
  const rows = (userId: string) => subscriptions.pushSubscriptionsOf([userId]);

  it('gives the public key and never the private one', async () => {
    const response = await request('GET', '/api/push/config');
    const keys = getOrCreateVapidKeys();
    expect(response.json()).toEqual({ publicKey: keys.publicKey });
    expect(response.body).not.toContain(keys.privateKey);
    enablePush(false);
    expect((await request('GET', '/api/push/config')).json()).toEqual({ publicKey: null });
    expect((await request('PUT', '/api/push/subscriptions', { endpoint: endpointOf('ana', 'n'), keys: clientKeys() })).statusCode).toBe(403);
  });

  it('binds a subscription to the session of the caller', async () => {
    subscriptions.deletePushSubscriptionsOf('ana');
    expect((await request('PUT', '/api/push/subscriptions', { endpoint: endpointOf('ana', 'n'), keys: clientKeys() })).statusCode).toBe(204);
    expect(rows('ana')).toMatchObject([{ endpoint: endpointOf('ana', 'n'), expiresAt: SESSION_END * 1000 }]);
  });

  it('refuses private addresses, bad keys and bots', async () => {
    const put = async (body: object) => (await request('PUT', '/api/push/subscriptions', body)).statusCode;
    expect(await put({ endpoint: 'https://internal.example/p', keys: clientKeys() })).toBe(400);
    expect(await put({ endpoint: 'http://push.example/p', keys: clientKeys() })).toBe(400);
    expect(await put({ endpoint: endpointOf('ana', 'n'), keys: { ...clientKeys(), auth: 'short' } })).toBe(400);
    caller.bot = true;
    expect(await put({ endpoint: endpointOf('ana', 'n'), keys: clientKeys() })).toBe(403);
    expect(rows('ana')).toHaveLength(1);
  });

  it('deletes only what the caller holds', async () => {
    expect((await request('DELETE', '/api/push/subscriptions', { endpoint: endpointOf('ben') })).statusCode).toBe(204);
    expect(rows('ben')).toHaveLength(1);
    await request('DELETE', '/api/push/subscriptions', { endpoint: endpointOf('ana') });
    expect(rows('ana')).toEqual([]);
  });
});
