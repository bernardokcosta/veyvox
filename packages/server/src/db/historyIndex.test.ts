import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import { migrate } from 'drizzle-orm/better-sqlite3/migrator';
import { fileURLToPath } from 'node:url';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';

/** The history queries of routes/messages.ts and routes/dm.ts, as SQLite plans them. */
describe('history page indexes', () => {
  const db = new Database(':memory:');
  beforeAll(() => migrate(drizzle(db), { migrationsFolder: fileURLToPath(new URL('../../drizzle', import.meta.url)) }));
  afterAll(() => { db.close(); });

  it.each([
    ['messages', 'channel_id', 'idx_messages_channel_history'],
    ['dm_messages', 'dm_channel_id', 'idx_dm_messages_channel_history'],
  ])('reads a page of %s in order, without sorting the channel', (table, channelColumn, index) => {
    for (const cursor of ['', "AND id < '5'"]) {
      const plan = db
        .prepare(`EXPLAIN QUERY PLAN SELECT * FROM ${table} WHERE ${channelColumn} = 'c' ${cursor} ORDER BY created_at DESC, id DESC LIMIT 50`)
        .all() as { detail: string }[];
      const text = plan.map((step) => step.detail).join('\n');
      expect(text).toContain(index);
      expect(text).not.toContain('TEMP B-TREE');
    }
  });
});
