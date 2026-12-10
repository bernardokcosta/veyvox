import Database from 'better-sqlite3';
import { readMigrationFiles } from 'drizzle-orm/migrator';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { runMigrations } from '../db/migrationRunner.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const migrationsFolder = path.resolve(__dirname, '../../drizzle');

/**
 * Applies migrations up to and including `0056_harsh_speed_demon` (the last
 * migration before the generic game platform tables) and records them in
 * `__drizzle_migrations` so `runMigrations` executes only the newer migrations.
 */
function createPreGamesPlatformDb(): Database.Database {
  const db = new Database(':memory:');
  db.pragma('foreign_keys = OFF');
  const all = readMigrationFiles({ migrationsFolder });
  const cutoffIdx = all.findIndex((m) =>
    m.sql.some((s) => s.includes('ALTER TABLE `juno_round_participants` ADD `team` integer')),
  );
  expect(cutoffIdx).toBeGreaterThanOrEqual(0);

  db.exec('CREATE TABLE IF NOT EXISTS "__drizzle_migrations" (id SERIAL PRIMARY KEY, hash text NOT NULL, created_at numeric)');
  const record = db.prepare('INSERT INTO __drizzle_migrations (hash, created_at) VALUES (?, ?)');

  for (let i = 0; i <= cutoffIdx; i += 1) {
    const migration = all[i]!;
    for (const statement of migration.sql) {
      const cleaned = statement.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*--[^\r\n]*/gm, '').trim();
      if (!cleaned) continue;
      if (/^PRAGMA\s+foreign_keys\s*=\s*(?:ON|OFF|1|0)\s*;?$/i.test(cleaned)) continue;
      db.exec(statement);
    }
    record.run(migration.hash, migration.folderMillis);
  }

  db.pragma('foreign_keys = ON');
  return db;
}

describe('game platform schema & Juno history migration', () => {
  it('migrates legacy juno_* rows into game_* with game_id = "juno" and score = card_count', () => {
    const db = createPreGamesPlatformDb();
    try {
      const now = 1_750_000_000_000;
      db.prepare('INSERT INTO users (id, username, password_hash, created_at) VALUES (?, ?, ?, ?)').run('u1', 'alice', 'hash', now);
      db.prepare('INSERT INTO users (id, username, password_hash, created_at) VALUES (?, ?, ?, ?)').run('u2', 'bob', 'hash', now);
      db.prepare('INSERT INTO users (id, username, password_hash, created_at) VALUES (?, ?, ?, ?)').run('u3', 'carol', 'hash', now);
      db.prepare('INSERT INTO spaces (id, name, owner_id, created_at) VALUES (?, ?, ?, ?)').run('s1', 'Main Space', 'u1', now);
      db.prepare('INSERT INTO channels (id, space_id, name, type, created_at) VALUES (?, ?, ?, ?, ?)').run('c1', 's1', 'Voice', 'voice', now);
      db.prepare('INSERT INTO instance_settings (id, updated_at) VALUES (1, ?)').run(now);

      // Seed legacy Juno round results (one with channel, one with null channel)
      db.prepare(
        'INSERT INTO juno_round_results (round_id, space_id, channel_id, finished_at, scoring_version) VALUES (?, ?, ?, ?, ?)',
      ).run('r1', 's1', 'c1', now + 1000, 1);
      db.prepare(
        'INSERT INTO juno_round_results (round_id, space_id, channel_id, finished_at, scoring_version) VALUES (?, ?, ?, ?, ?)',
      ).run('r2', 's1', null, now + 2000, 2);

      // Seed legacy Juno participants (completed, duos with team, abandoned with null place/card_count)
      db.prepare(
        'INSERT INTO juno_round_participants (round_id, user_id, place, team, card_count, xp, outcome) VALUES (?, ?, ?, ?, ?, ?, ?)',
      ).run('r1', 'u1', 1, null, 0, 120, 'completed');
      db.prepare(
        'INSERT INTO juno_round_participants (round_id, user_id, place, team, card_count, xp, outcome) VALUES (?, ?, ?, ?, ?, ?, ?)',
      ).run('r1', 'u2', 2, null, 4, 60, 'completed');
      db.prepare(
        'INSERT INTO juno_round_participants (round_id, user_id, place, team, card_count, xp, outcome) VALUES (?, ?, ?, ?, ?, ?, ?)',
      ).run('r2', 'u1', 1, 1, 0, 100, 'completed');
      db.prepare(
        'INSERT INTO juno_round_participants (round_id, user_id, place, team, card_count, xp, outcome) VALUES (?, ?, ?, ?, ?, ?, ?)',
      ).run('r2', 'u3', null, 2, null, 0, 'abandoned');

      // Seed legacy Juno player stats
      db.prepare(
        'INSERT INTO juno_player_stats (space_id, user_id, total_xp, wins, completed_rounds) VALUES (?, ?, ?, ?, ?)',
      ).run('s1', 'u1', 220, 2, 2);
      db.prepare(
        'INSERT INTO juno_player_stats (space_id, user_id, total_xp, wins, completed_rounds) VALUES (?, ?, ?, ?, ?)',
      ).run('s1', 'u2', 60, 0, 1);

      runMigrations(db, { migrationsFolder, beforeChanges: () => {} });

      // instance_settings.default_games_seeded defaults to 0
      const settings = db.prepare('SELECT default_games_seeded FROM instance_settings WHERE id = 1').get() as {
        default_games_seeded: number;
      };
      expect(settings.default_games_seeded).toBe(0);

      // game_round_results migrated
      const rounds = db
        .prepare('SELECT game_id, round_id, space_id, channel_id, finished_at, scoring_version FROM game_round_results ORDER BY round_id')
        .all();
      expect(rounds).toEqual([
        { game_id: 'juno', round_id: 'r1', space_id: 's1', channel_id: 'c1', finished_at: now + 1000, scoring_version: 1 },
        { game_id: 'juno', round_id: 'r2', space_id: 's1', channel_id: null, finished_at: now + 2000, scoring_version: 2 },
      ]);

      // game_round_participants migrated with score = card_count
      const participants = db
        .prepare('SELECT game_id, round_id, user_id, place, team, score, xp, outcome FROM game_round_participants ORDER BY round_id, user_id')
        .all();
      expect(participants).toEqual([
        { game_id: 'juno', round_id: 'r1', user_id: 'u1', place: 1, team: null, score: 0, xp: 120, outcome: 'completed' },
        { game_id: 'juno', round_id: 'r1', user_id: 'u2', place: 2, team: null, score: 4, xp: 60, outcome: 'completed' },
        { game_id: 'juno', round_id: 'r2', user_id: 'u1', place: 1, team: 1, score: 0, xp: 100, outcome: 'completed' },
        { game_id: 'juno', round_id: 'r2', user_id: 'u3', place: null, team: 2, score: null, xp: 0, outcome: 'abandoned' },
      ]);

      // game_player_stats migrated
      const stats = db
        .prepare('SELECT game_id, space_id, user_id, total_xp, wins, completed_rounds FROM game_player_stats ORDER BY user_id')
        .all();
      expect(stats).toEqual([
        { game_id: 'juno', space_id: 's1', user_id: 'u1', total_xp: 220, wins: 2, completed_rounds: 2 },
        { game_id: 'juno', space_id: 's1', user_id: 'u2', total_xp: 60, wins: 0, completed_rounds: 1 },
      ]);
    } finally {
      db.close();
    }
  });

  it('enforces constraints and cascading deletes on installed_games, space_enabled_games, and game_* tables', () => {
    const db = new Database(':memory:');
    try {
      runMigrations(db, { migrationsFolder, beforeChanges: () => {} });
      const now = 1_750_000_000_000;

      db.prepare('INSERT INTO users (id, username, password_hash, created_at) VALUES (?, ?, ?, ?)').run('u1', 'alice', 'hash', now);
      db.prepare('INSERT INTO spaces (id, name, owner_id, created_at) VALUES (?, ?, ?, ?)').run('s1', 'Space 1', 'u1', now);
      db.prepare('INSERT INTO spaces (id, name, owner_id, created_at) VALUES (?, ?, ?, ?)').run('s2', 'Space 2', 'u1', now);
      db.prepare('INSERT INTO channels (id, space_id, name, type, created_at) VALUES (?, ?, ?, ?, ?)').run('c1', 's1', 'Voice', 'voice', now);

      // installed_games defaults & unique manifest_url
      db.prepare(
        'INSERT INTO installed_games (id, manifest_url, name, version, installed_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)',
      ).run('juno', 'https://example.com/juno/manifest.json', 'Juno', '1.0.0', now, now);

      const gameRow = db.prepare('SELECT auto_update, enabled_by_default, status, capabilities_json, min_players, max_players FROM installed_games WHERE id = ?').get('juno');
      expect(gameRow).toEqual({
        auto_update: 1,
        enabled_by_default: 1,
        status: 'installing',
        capabilities_json: '{}',
        min_players: 1,
        max_players: 16,
      });

      expect(() =>
        db.prepare(
          'INSERT INTO installed_games (id, manifest_url, name, version, installed_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)',
        ).run('juno-dup', 'https://example.com/juno/manifest.json', 'Juno Dup', '1.0.0', now, now),
      ).toThrow();

      // space_enabled_games cascade on game delete and space delete
      db.prepare(
        'INSERT INTO installed_games (id, manifest_url, name, version, installed_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)',
      ).run('chess', 'https://example.com/chess/manifest.json', 'Chess', '1.0.0', now, now);

      db.prepare('INSERT INTO space_enabled_games (space_id, game_id, enabled, updated_at) VALUES (?, ?, ?, ?)').run('s1', 'juno', 1, now);
      db.prepare('INSERT INTO space_enabled_games (space_id, game_id, enabled, updated_at) VALUES (?, ?, ?, ?)').run('s1', 'chess', 0, now);
      db.prepare('INSERT INTO space_enabled_games (space_id, game_id, enabled, updated_at) VALUES (?, ?, ?, ?)').run('s2', 'juno', 1, now);

      // Deleting 'chess' cascades only chess rows
      db.prepare('DELETE FROM installed_games WHERE id = ?').run('chess');
      expect(db.prepare('SELECT space_id, game_id FROM space_enabled_games ORDER BY space_id, game_id').all()).toEqual([
        { space_id: 's1', game_id: 'juno' },
        { space_id: 's2', game_id: 'juno' },
      ]);

      // Deleting 's2' cascades s2 rows
      db.prepare('DELETE FROM spaces WHERE id = ?').run('s2');
      expect(db.prepare('SELECT space_id, game_id FROM space_enabled_games').all()).toEqual([
        { space_id: 's1', game_id: 'juno' },
      ]);

      // game_round_results + game_round_participants constraints & cascades
      db.prepare(
        'INSERT INTO game_round_results (game_id, round_id, space_id, channel_id, finished_at, scoring_version) VALUES (?, ?, ?, ?, ?, ?)',
      ).run('juno', 'r1', 's1', 'c1', now, 1);

      // Reject negative xp
      expect(() =>
        db.prepare(
          'INSERT INTO game_round_participants (game_id, round_id, user_id, place, score, xp, outcome) VALUES (?, ?, ?, ?, ?, ?, ?)',
        ).run('juno', 'r1', 'u1', 1, 0, -5, 'completed'),
      ).toThrow();

      // Reject place < 1
      expect(() =>
        db.prepare(
          'INSERT INTO game_round_participants (game_id, round_id, user_id, place, score, xp, outcome) VALUES (?, ?, ?, ?, ?, ?, ?)',
        ).run('juno', 'r1', 'u1', 0, 0, 10, 'completed'),
      ).toThrow();

      // Allow place >= 1 (including > 6) and negative score
      db.prepare(
        'INSERT INTO game_round_participants (game_id, round_id, user_id, place, score, xp, outcome) VALUES (?, ?, ?, ?, ?, ?, ?)',
      ).run('juno', 'r1', 'u1', 10, -25, 10, 'completed');

      // Deleting channel sets channel_id to NULL on game_round_results
      db.prepare('DELETE FROM channels WHERE id = ?').run('c1');
      expect(db.prepare('SELECT channel_id FROM game_round_results WHERE game_id = ? AND round_id = ?').get('juno', 'r1')).toEqual({
        channel_id: null,
      });

      // Deleting game_round_results cascades to game_round_participants
      db.prepare('DELETE FROM game_round_results WHERE game_id = ? AND round_id = ?').run('juno', 'r1');
      expect(db.prepare('SELECT COUNT(*) AS count FROM game_round_participants').get()).toEqual({ count: 0 });

      // game_player_stats constraints & multi-game separation
      db.prepare(
        'INSERT INTO game_player_stats (game_id, space_id, user_id, total_xp, wins, completed_rounds) VALUES (?, ?, ?, ?, ?, ?)',
      ).run('juno', 's1', 'u1', 100, 1, 2);
      db.prepare(
        'INSERT INTO game_player_stats (game_id, space_id, user_id, total_xp, wins, completed_rounds) VALUES (?, ?, ?, ?, ?, ?)',
      ).run('chess', 's1', 'u1', 250, 3, 5);

      // Reject negative total_xp
      expect(() =>
        db.prepare(
          'INSERT INTO game_player_stats (game_id, space_id, user_id, total_xp, wins, completed_rounds) VALUES (?, ?, ?, ?, ?, ?)',
        ).run('poker', 's1', 'u1', -1, 0, 0),
      ).toThrow();

      // Reject completed_rounds < wins
      expect(() =>
        db.prepare(
          'INSERT INTO game_player_stats (game_id, space_id, user_id, total_xp, wins, completed_rounds) VALUES (?, ?, ?, ?, ?, ?)',
        ).run('poker', 's1', 'u1', 50, 2, 1),
      ).toThrow();

      // Deleting space cascades game_player_stats
      db.prepare('DELETE FROM spaces WHERE id = ?').run('s1');
      expect(db.prepare('SELECT COUNT(*) AS count FROM game_player_stats').get()).toEqual({ count: 0 });
    } finally {
      db.close();
    }
  });
});
