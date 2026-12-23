import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import Database from 'better-sqlite3';
import { expect, it } from 'vitest';
import { runMigrations } from './migrationRunner.js';

const folder = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../drizzle');

/** The `messages` table is rebuilt to let a webhook's message have no account. */
it('keeps messages, their replies, reactions and the unread index through the webhook migration', () => {
  const before = fs.mkdtempSync(path.join(os.tmpdir(), 'webhook-migration-'));
  const db = new Database(':memory:');
  try {
    fs.cpSync(folder, before, { recursive: true });
    const journalFile = path.join(before, 'meta/_journal.json');
    const journal = JSON.parse(fs.readFileSync(journalFile, 'utf8')) as { entries: { tag: string }[] };
    const at = journal.entries.findIndex(({ tag }) => fs.readFileSync(path.join(folder, `${tag}.sql`), 'utf8').includes('CREATE TABLE `webhooks`'));
    fs.writeFileSync(journalFile, JSON.stringify({ ...journal, entries: journal.entries.slice(0, at) }));
    runMigrations(db, { migrationsFolder: before, beforeChanges: () => {} });
    db.exec(`
      INSERT INTO users (id, username, password_hash, created_at) VALUES ('u', 'u', 'x', 1);
      INSERT INTO spaces (id, name, owner_id, created_at) VALUES ('s', 's', 'u', 1);
      INSERT INTO channels (id, space_id, name, type, created_at) VALUES ('c', 's', 'c', 'text', 1);
      INSERT INTO messages (id, channel_id, user_id, content, created_at) VALUES ('1', 'c', 'u', 'first', 1);
      INSERT INTO messages (id, channel_id, user_id, reply_to_id, content, created_at) VALUES ('2', 'c', 'u', '1', 'second', 2);
      INSERT INTO reactions (id, message_id, user_id, emoji, created_at) VALUES ('r', '1', 'u', 'x', 1);
    `);
    runMigrations(db, { migrationsFolder: folder, beforeChanges: () => {} });
    expect(db.prepare('SELECT id, user_id, reply_to_id, content FROM messages ORDER BY id').all()).toEqual([
      { id: '1', user_id: 'u', reply_to_id: null, content: 'first' },
      { id: '2', user_id: 'u', reply_to_id: '1', content: 'second' },
    ]);
    expect(db.prepare('SELECT message_id FROM reactions').all()).toEqual([{ message_id: '1' }]);
    const plan = db.prepare("EXPLAIN QUERY PLAN SELECT 1 FROM messages WHERE channel_id = 'c' AND CAST(id AS INTEGER) > 1").all();
    expect(JSON.stringify(plan)).toContain('idx_messages_channel_unread');
  } finally {
    db.close();
    fs.rmSync(before, { recursive: true, force: true });
  }
});
