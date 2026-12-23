import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import * as schema from '../db/schema.js';
import { buildNativeDatabase, seedNativeUser } from '../testing/standaloneUpgrade.js';
import { tombstoneUser } from './userDeletion.js';
import { issueBotToken, verifyBotToken } from './botTokens.js';

let sqlite: Database.Database;
let db: ReturnType<typeof drizzle<typeof schema>>;
const forceDisconnectUser = vi.fn();
vi.mock('../db/index.js', () => ({ getDb: () => db, getRawDb: () => sqlite, schema }));
vi.mock('../ws/handler.js', () => ({ connectionManager: { forceDisconnectUser } }));
beforeEach(() => {
  sqlite = new Database(':memory:'); buildNativeDatabase(sqlite); db = drizzle(sqlite, { schema });
  seedNativeUser(sqlite, 'owner'); seedNativeUser(sqlite, 'bot'); seedNativeUser(sqlite, 'other');
  sqlite.exec("UPDATE users SET username='legacy@old.invalid',avatar='native-avatar.webp',banner='native-banner.webp' WHERE id='owner'; UPDATE users SET is_bot=1,bot_owner_id='owner' WHERE id='bot'");
  forceDisconnectUser.mockReset();
});
afterEach(() => { sqlite.close(); vi.restoreAllMocks(); });
describe('native account and owned-bot deletion', () => {
  it('tombstones the stable local id, clears profile bytes and revokes/disconnects its owned bot without HTTP', async () => {
    const token = issueBotToken('bot', null).token;
    const other = sqlite.prepare("SELECT * FROM users WHERE id='other'").get(), fetch = vi.spyOn(globalThis, 'fetch');
    sqlite.exec("INSERT INTO push_subscriptions (endpoint,user_id,p256dh,auth,created_at,registered_at,expires_at) VALUES ('https://push.example/owner','owner','k','a',1,1,9999999999999),('https://push.example/other','other','k','a',1,1,9999999999999)");
    sqlite.exec("INSERT INTO dm_channels (id,created_at) VALUES ('dm',1); INSERT INTO sidebar_dms (user_id,dm_channel_id,position) VALUES ('owner','dm',0)");
    const files = tombstoneUser('owner', { purgeContent: false });
    expect(sqlite.prepare('SELECT user_id FROM push_subscriptions').all()).toEqual([{ user_id: 'other' }]);
    expect(sqlite.prepare('SELECT * FROM sidebar_dms').all()).toEqual([]);
    await vi.waitFor(() => expect(forceDisconnectUser).toHaveBeenCalledWith('bot'));
    expect(files.sort()).toEqual(['native-avatar.webp', 'native-banner.webp']);
    expect(sqlite.prepare("SELECT id,username,is_deleted,avatar,banner,status FROM users WHERE id='owner'").get()).toEqual({ id: 'owner', username: '!deleted:owner', is_deleted: 1, avatar: null, banner: null, status: 'offline' });
    expect(sqlite.prepare("SELECT is_deleted FROM users WHERE id='bot'").get()).toEqual({ is_deleted: 1 });
    expect(verifyBotToken(token)).toBe('invalid'); expect(sqlite.prepare("SELECT * FROM users WHERE id='other'").get()).toEqual(other);
    expect(fetch).not.toHaveBeenCalled(); expect(sqlite.pragma('foreign_key_check')).toEqual([]);
  });
  it('removes the account\'s own channel and category overrides, and no one else\'s', () => {
    sqlite.exec(`INSERT INTO spaces (id,name,owner_id,created_at) VALUES ('space','space','other',1);
      INSERT INTO channel_categories (id,space_id,name,created_at) VALUES ('category','space','category',1);
      INSERT INTO channels (id,space_id,name,type,created_at) VALUES ('channel','space','channel','text',1);`);
    for (const [table, column, id] of [['channel_overrides', 'channel_id', 'channel'], ['category_overrides', 'category_id', 'category']]) {
      const add = sqlite.prepare(`INSERT INTO ${table} (${column},target_type,target_id) VALUES (?,?,?)`);
      add.run(id, 'member', 'owner'); add.run(id, 'member', 'other'); add.run(id, 'role', 'owner');
    }
    tombstoneUser('owner');
    for (const table of ['channel_overrides', 'category_overrides']) {
      expect(sqlite.prepare(`SELECT target_type,target_id FROM ${table} ORDER BY target_type`).all())
        .toEqual([{ target_type: 'member', target_id: 'other' }, { target_type: 'role', target_id: 'owner' }]);
    }
  });
  it('ignores an absent account without changing other native rows', () => {
    const before = sqlite.prepare('SELECT * FROM users ORDER BY id').all();
    expect(tombstoneUser('absent')).toEqual([]); expect(sqlite.prepare('SELECT * FROM users ORDER BY id').all()).toEqual(before);
  });
});
