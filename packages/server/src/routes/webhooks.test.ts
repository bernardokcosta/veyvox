import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import Database from 'better-sqlite3';
import { eq } from 'drizzle-orm';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import { migrate } from 'drizzle-orm/better-sqlite3/migrator';
import Fastify, { type FastifyInstance } from 'fastify';
import { afterAll, afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ChannelWebhook, MessageWithUser } from '@veyvox/shared';
import { MAX_WEBHOOKS_PER_CHANNEL } from '@veyvox/shared/src/constants.js';
import { DEFAULT_EVERYONE_PERMISSIONS, permissionsToString } from '@veyvox/shared/src/permissions.js';
import { diagnosticRoute } from '@veyvox/shared/src/diagnostics.js';
import * as schema from '../db/schema.js';
import { PermissionBits } from '../utils/permissions.js';
import { setWorkerId } from '../utils/snowflake.js';

const uploadDir = fs.mkdtempSync(path.join(os.tmpdir(), 'webhooks-'));
setWorkerId(1);
let sqlite: Database.Database;
let testDb: ReturnType<typeof drizzle<typeof schema>>;
let app: FastifyInstance;
let currentUserId = 'manager';
const sendToChannel = vi.fn();
vi.mock('../db/index.js', () => ({ getDb: () => testDb, getRawDb: () => sqlite, schema }));
vi.mock('../utils/auth.js', () => ({ authenticate: async (req: { userId?: string }) => { req.userId = currentUserId; } }));
vi.mock('../ws/handler.js', () => ({ connectionManager: {
  sendToChannel: (...args: unknown[]) => sendToChannel(...args),
  sendToUser: () => {},
  getUserSpaceEntries: () => [],
  getRoomParticipants: () => new Set<string>(),
} }));
vi.mock('../config.js', async (original) => {
  const real = await original<typeof import('../config.js')>();
  return { ...real, config: { ...real.config, uploadDir } };
});

const migrationsFolder = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../drizzle');

beforeEach(async () => {
  sqlite = new Database(':memory:');
  sqlite.pragma('foreign_keys = OFF');
  migrate(drizzle(sqlite), { migrationsFolder });
  sqlite.pragma('foreign_keys = ON');
  testDb = drizzle(sqlite, { schema });
  currentUserId = 'manager';
  sendToChannel.mockClear();
  for (const id of ['owner', 'manager', 'member', 'outsider']) {
    testDb.insert(schema.users).values({ id, username: id, passwordHash: 'x', createdAt: 1 }).run();
  }
  testDb.insert(schema.spaces).values({ id: 'space', name: 'space', ownerId: 'owner', createdAt: 1 }).run();
  for (const userId of ['owner', 'manager', 'member']) {
    testDb.insert(schema.spaceMembers).values({ spaceId: 'space', userId, joinedAt: 1 }).run();
  }
  testDb.insert(schema.channels).values([
    { id: 'chat', spaceId: 'space', name: 'chat', type: 'text', createdAt: 1 },
    { id: 'other', spaceId: 'space', name: 'other', type: 'text', createdAt: 1 },
    { id: 'voice', spaceId: 'space', name: 'voice', type: 'voice', createdAt: 1 },
  ]).run();
  testDb.insert(schema.roles).values([
    { id: 'space', spaceId: 'space', name: '@everyone', permissions: permissionsToString(DEFAULT_EVERYONE_PERMISSIONS), position: 0, createdAt: 1 },
    { id: '100', spaceId: 'space', name: 'Manager', permissions: PermissionBits.MANAGE_WEBHOOKS.toString(), position: 1, createdAt: 1 },
    { id: '200', spaceId: 'space', name: 'On call', permissions: '0', position: 2, mentionable: 1, createdAt: 1 },
  ]).run();
  testDb.insert(schema.memberRoles).values({ spaceId: 'space', userId: 'manager', roleId: '100' }).run();
  const { webhookRoutes } = await import('./webhooks.js');
  const { messageRoutes } = await import('./messages.js');
  const { pinRoutes } = await import('./pins.js');
  const { channelRoutes } = await import('./channels.js');
  const { searchRoutes } = await import('./search.js');
  app = Fastify();
  await app.register(webhookRoutes);
  await app.register(messageRoutes);
  await app.register(pinRoutes);
  await app.register(channelRoutes);
  await app.register(searchRoutes);
});

afterEach(async () => {
  await app.close();
  sqlite.close();
});
afterAll(() => { fs.rmSync(uploadDir, { recursive: true, force: true }); });

const as = (user: string) => { currentUserId = user; };
type Method = 'GET' | 'POST' | 'PATCH' | 'DELETE';
const call = (method: Method, url: string, payload?: Record<string, unknown>) => app.inject({ method, url, ...(payload ? { payload } : {}) });
const COLLECTION = '/api/channels/chat/webhooks';

async function issue(): Promise<{ webhook: ChannelWebhook; token: string; url: string }> {
  const res = await call('POST', COLLECTION, { name: 'Deploys' });
  expect(res.statusCode).toBe(201);
  const body = res.json<{ webhook: ChannelWebhook; token: string }>();
  return { ...body, url: `/api/webhooks/${body.webhook.id}/${body.token}` };
}

/** The message the last `message_created` event carried. */
const sent = () => (sendToChannel.mock.lastCall?.[2] as { message: MessageWithUser }).message;

function hide(channelId: string) {
  testDb.insert(schema.channelOverrides).values({
    channelId, targetType: 'role', targetId: 'space', allow: '0', deny: PermissionBits.VIEW_CHANNEL.toString(),
  }).run();
}

function upload(filename: string, uploaderId: string) {
  fs.writeFileSync(path.join(uploadDir, filename), 'image');
  testDb.insert(schema.attachments).values({
    id: `att-${filename}`, filename, originalName: filename, mimetype: 'image/png', size: 5, uploaderId, createdAt: 1,
  }).run();
}
const onDisk = (filename: string) => fs.existsSync(path.join(uploadDir, filename));

describe('managing webhooks', () => {
  it('shows the token once and stores only its hash', async () => {
    const { webhook, token, url } = await issue();
    // What the server's log keeps of a request to it.
    expect(diagnosticRoute(url)).toBe('/api/webhooks/:id/:id');
    expect(token).toMatch(/^bsw_[A-Za-z0-9_-]{43}$/);
    const row = testDb.select().from(schema.webhooks).get();
    expect(row?.tokenHash).toBe(createHash('sha256').update(token).digest('hex'));
    const list = await call('GET', COLLECTION);
    expect(list.json()).toEqual({ webhooks: [webhook] });
    expect(webhook).toEqual({ id: row?.id, channelId: 'chat', name: 'Deploys', avatar: null, createdAt: row?.createdAt, active: true });
  });

  it('needs MANAGE_WEBHOOKS and sight of the channel, on every route', async () => {
    const { webhook } = await issue();
    const item = `${COLLECTION}/${webhook.id}`;
    const attempts = () => Promise.all([
      call('GET', COLLECTION), call('POST', COLLECTION, { name: 'x' }), call('PATCH', item, { name: 'x' }),
      call('POST', `${item}/rotate`), call('DELETE', item),
    ]);
    for (const user of ['member', 'outsider']) {
      as(user);
      for (const res of await attempts()) expect(res.statusCode).toBe(403);
    }
    as('manager');
    hide('chat');
    for (const res of await attempts()) {
      expect(res.statusCode).toBe(403);
      expect(res.json().details).toEqual({ permission: 'VIEW_CHANNEL' });
    }
    expect(testDb.select().from(schema.webhooks).get()?.name).toBe('Deploys');
  });

  it('keeps a webhook to its own channel, text channels only, up to the limit', async () => {
    const { webhook } = await issue();
    expect((await call('DELETE', `/api/channels/other/webhooks/${webhook.id}`)).statusCode).toBe(404);
    expect((await call('GET', '/api/channels/voice/webhooks')).json().code).toBe('channel_not_found');
    expect((await call('POST', COLLECTION, { name: ' \n ' })).statusCode).toBe(400);
    for (let i = 1; i < MAX_WEBHOOKS_PER_CHANNEL; i++) await issue();
    const full = await call('POST', COLLECTION, { name: 'one more' });
    expect(full.statusCode).toBe(409);
    expect(full.json().code).toBe('webhook_limit_reached');
  });

  it('takes only the caller\'s own loose upload as an avatar, and keeps the file while a message shows it', async () => {
    const { webhook, url } = await issue();
    const item = `${COLLECTION}/${webhook.id}`;
    upload('mine.png', 'manager');
    upload('theirs.png', 'member');
    for (const avatar of ['theirs.png', '../mine.png', 'https://example.com/a.png', 'missing.png']) {
      expect((await call('PATCH', item, { avatar })).json().code).toBe('avatar_url_invalid');
    }
    expect((await call('PATCH', item, { avatar: 'mine.png' })).json().avatar).toBe('mine.png');
    expect(testDb.select().from(schema.attachments).all().map((a) => a.filename)).toEqual(['theirs.png']);
    await call('POST', url, { content: 'hi' });
    expect(sent().user.avatar).toBe('mine.png');

    await call('PATCH', item, { avatar: null });
    expect(onDisk('mine.png')).toBe(true);
    as('owner');
    expect((await call('DELETE', '/api/channels/chat')).statusCode).toBe(200);
    expect(onDisk('mine.png')).toBe(false);
    expect(testDb.select().from(schema.webhooks).all()).toEqual([]);
    expect(testDb.select().from(schema.webhookMessages).all()).toEqual([]);
  });
});

describe('posting through a webhook', () => {
  it('answers an unknown id and a wrong token alike, and stops the old URL on rotation', async () => {
    const { webhook, token, url } = await issue();
    for (const bad of [`/api/webhooks/${webhook.id}/${token}x`, `/api/webhooks/1/${token}`, `/api/webhooks/${webhook.id}/${webhook.id}`]) {
      const res = await call('POST', bad, { content: 'x' });
      expect([res.statusCode, res.json().code]).toEqual([404, 'not_found']);
    }
    const rotated = await call('POST', `${COLLECTION}/${webhook.id}/rotate`);
    expect((await call('POST', url, { content: 'x' })).statusCode).toBe(404);
    expect((await call('POST', `/api/webhooks/${webhook.id}/${rotated.json().token}`, { content: 'x' })).statusCode).toBe(204);
  });

  it('refuses while the issuer could not post there, until another manager takes the URL over', async () => {
    const { webhook, url } = await issue();
    testDb.delete(schema.memberRoles).run();
    expect((await call('POST', url, { content: 'x' })).statusCode).toBe(403);
    expect(testDb.select().from(schema.messages).all()).toEqual([]);
    as('owner');
    expect((await call('GET', COLLECTION)).json().webhooks[0].active).toBe(false);
    const rotated = await call('POST', `${COLLECTION}/${webhook.id}/rotate`);
    expect(rotated.json().webhook.active).toBe(true);
    expect((await call('POST', `/api/webhooks/${webhook.id}/${rotated.json().token}`, { content: 'x' })).statusCode).toBe(204);
  });

  it('never makes @everyone a mention, and lets only mentionable roles alert', async () => {
    // The issuer may mention everyone; the holder of the URL may not.
    testDb.update(schema.roles).set({ permissions: (PermissionBits.MANAGE_WEBHOOKS | PermissionBits.MENTION_EVERYONE).toString() })
      .where(eq(schema.roles.id, '100')).run();
    const { url } = await issue();
    const content = '@everyone @here <@&100> <@&200> <@&space> <@&owner>';
    expect((await call('POST', url, { content, allowed_mentions: { parse: ['everyone', 'roles'] } })).statusCode).toBe(204);
    expect(sent()).toMatchObject({ content, mentionEveryone: false, mentionRoleIds: ['200'] });
    const [stored] = (await call('GET', '/api/channels/chat/messages')).json<MessageWithUser[]>();
    expect(stored).toMatchObject({ content, mentionEveryone: false, mentionRoleIds: ['200'] });
  });

  it('keeps the author each message was sent under, after a rename and after deletion', async () => {
    const { webhook, url } = await issue();
    await call('POST', url, { content: 'one', username: 'CI', avatar_url: 'https://example.com/a.png' });
    await call('PATCH', `${COLLECTION}/${webhook.id}`, { name: 'Renamed' });
    await call('POST', url, { embeds: [{ title: 'Two' }] });
    await call('DELETE', `${COLLECTION}/${webhook.id}`);
    expect((await call('POST', url, { content: 'x' })).statusCode).toBe(404);

    as('member');
    const second = sent();
    await call('POST', '/api/channels/chat/pins', { messageId: second.id });
    const reply = await call('POST', '/api/channels/chat/messages', { content: 'ok', replyToId: second.id });
    expect(reply.json().replyTo).toMatchObject({ userId: `webhook:${webhook.id}`, user: { displayName: 'Renamed' }, embeds: [{ title: 'Two' }] });
    const history = (await call('GET', '/api/channels/chat/messages')).json<MessageWithUser[]>();
    const byContent = (content: string | null) => history.find((m) => m.content === content);
    expect(byContent('one')).toMatchObject({
      userId: `webhook:${webhook.id}`, webhookId: webhook.id, webhookName: 'Deploys',
      user: { displayName: 'CI', avatar: 'https://example.com/a.png', isAdmin: false },
    });
    expect(byContent(null)).toMatchObject({ user: { displayName: 'Renamed' }, embeds: [{ embedType: 'webhook', title: 'Two', messageId: second.id }] });
    expect(byContent('ok')).not.toHaveProperty('webhookId');
    // No account was made for it.
    expect(testDb.select().from(schema.users).all()).toHaveLength(4);
  });

  it('can be found, pinned, bookmarked and counted as unread, edited by nobody, and deleted with MANAGE_MESSAGES', async () => {
    const { webhook, url } = await issue();
    await call('POST', url, { content: 'hello' });
    const { id } = sent();
    expect((await call('GET', '/api/channels/chat/search?q=hello')).json()).toMatchObject({ totalCount: 1, results: [{ id, user: { displayName: 'Deploys' } }] });
    const { countChannelUnread } = await import('../ws/channelUnreadCounts.js');
    expect(countChannelUnread('member', 'chat', '0')).toBe(1);
    const { createBookmark } = await import('../utils/bookmarks.js');
    expect(createBookmark('member', 'channel', id)).toMatchObject({ ok: true, bookmark: { authorId: `webhook:${webhook.id}`, authorName: 'Deploys' } });

    expect((await call('PATCH', `/api/messages/${id}`, { content: 'changed' })).json().code).toBe('message_edit_not_author');
    expect((await call('DELETE', `/api/messages/${id}`)).statusCode).toBe(403);
    as('owner');
    expect((await call('POST', '/api/channels/chat/pins', { messageId: id })).statusCode).toBe(201);
    expect((await call('GET', '/api/channels/chat/pins')).json().pins[0].message.user.displayName).toBe('Deploys');
    expect((await call('DELETE', `/api/messages/${id}`)).statusCode).toBe(200);
    expect(testDb.select().from(schema.webhookMessages).all()).toEqual([]);
  });

  it('limits messages per webhook, whichever address they come from', async () => {
    const { WEBHOOK_MESSAGE_LIMIT } = await import('./webhooks.js');
    const first = await issue();
    const second = await issue();
    for (let i = 0; i < WEBHOOK_MESSAGE_LIMIT.capacity; i++) expect((await call('POST', first.url, { content: 'x' })).statusCode).toBe(204);
    const limited = await app.inject({ method: 'POST', url: first.url, payload: { content: 'x' }, remoteAddress: '203.0.113.9' });
    expect(limited.statusCode).toBe(429);
    expect(limited.headers['retry-after']).toBe('2');
    expect((await call('POST', second.url, { content: 'x' })).statusCode).toBe(204);
  });

  it('answers as Discord does with ?wait=true', async () => {
    const { webhook, url } = await issue();
    const res = await call('POST', `${url}?wait=true`, { content: 'hi', embeds: [{ title: 'T', color: 255 }] });
    expect(res.statusCode).toBe(200);
    expect(res.json()).toMatchObject({ id: sent().id, webhook_id: webhook.id, channel_id: 'chat', content: 'hi', embeds: [{ title: 'T', color: 255 }] });
  });

  it('takes Slack bodies as JSON and as a form, and forms nowhere else', async () => {
    const { url } = await issue();
    const json = await call('POST', `${url}/slack`, { text: '*up*' });
    expect([json.statusCode, json.body]).toEqual([200, 'ok']);
    expect(sent().content).toBe('**up**');
    const form = (target: string) => app.inject({
      method: 'POST', url: target, headers: { 'content-type': 'application/x-www-form-urlencoded' },
      payload: new URLSearchParams({ payload: JSON.stringify({ text: 'form' }) }).toString(),
    });
    expect((await form(`${url}/slack`)).statusCode).toBe(200);
    expect(sent().content).toBe('form');
    expect((await form(url)).statusCode).toBe(415);
  });
});
