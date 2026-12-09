import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { eq } from 'drizzle-orm';
import type { GameRoundSettlementInput } from '@veyvox/shared/src/games.js';
import * as schema from '../db/schema.js';
import { createJunoTestDb, seedJunoTestDb } from './gameTestDb.js';

let fixture: ReturnType<typeof createJunoTestDb>;
vi.mock('../db/index.js', () => ({ getDb: () => fixture.db, getRawDb: () => fixture.sqlite, schema }));

import {
  GameProgressionError,
  getSanitizedSpaceProfiles,
  readGameRanking,
  settleGameRound,
} from './gameProgression.js';
import { tombstoneUser } from '../utils/userDeletion.js';

function makeSettlement(overrides: Partial<GameRoundSettlementInput> = {}): GameRoundSettlementInput {
  return {
    roundId: 'round-1',
    spaceId: 'space',
    channelId: 'voice',
    scoringVersion: 1,
    finishedAt: 1_750_000_000_000,
    participants: [
      { userId: 'a', place: 1, score: 0, xp: 120, outcome: 'completed', team: null },
      { userId: 'b', place: 2, score: 4, xp: 80, outcome: 'completed', team: null },
      { userId: 'c', place: 3, score: -10, xp: 40, outcome: 'completed', team: null },
      { userId: 'd', place: null, score: null, xp: 0, outcome: 'abandoned', team: null },
    ],
    ...overrides,
  };
}

beforeEach(() => {
  fixture = createJunoTestDb();
  seedJunoTestDb(fixture.db);
});

afterEach(() => {
  fixture.sqlite.close();
});

describe('settleGameRound', () => {
  it('atomically settles a round and returns stored awards idempotently on retries', () => {
    const input = makeSettlement();
    const first = settleGameRound('juno', input, fixture.db);

    expect(first).toEqual({
      roundId: 'round-1',
      status: 'credited',
      participants: [
        { userId: 'a', place: 1, team: null, score: 0, xp: 120, outcome: 'completed' },
        { userId: 'b', place: 2, team: null, score: 4, xp: 80, outcome: 'completed' },
        { userId: 'c', place: 3, team: null, score: -10, xp: 40, outcome: 'completed' },
        { userId: 'd', place: null, team: null, score: null, xp: 0, outcome: 'abandoned' },
      ],
    });

    // Repeating with the same roundId (even with mutated XP) must not double-credit.
    const mutatedRetry = makeSettlement({
      participants: [
        { userId: 'a', place: 1, score: 0, xp: 9999, outcome: 'completed' },
        { userId: 'b', place: 2, score: 4, xp: 9999, outcome: 'completed' },
      ],
    });
    const second = settleGameRound('juno', mutatedRetry, fixture.db);
    expect(second).toEqual(first);

    expect(
      fixture.db.select().from(schema.gamePlayerStats).where(eq(schema.gamePlayerStats.userId, 'a')).get(),
    ).toMatchObject({ gameId: 'juno', spaceId: 'space', totalXp: 120, wins: 1, completedRounds: 1 });
    expect(
      fixture.db.select().from(schema.gamePlayerStats).where(eq(schema.gamePlayerStats.userId, 'b')).get(),
    ).toMatchObject({ gameId: 'juno', spaceId: 'space', totalXp: 80, wins: 0, completedRounds: 1 });
    // Abandoned participant has no stats row created.
    expect(
      fixture.db.select().from(schema.gamePlayerStats).where(eq(schema.gamePlayerStats.userId, 'd')).all(),
    ).toEqual([]);
  });

  it('supports places > 6, teams, ISO finishedAt strings, and null/missing channels', () => {
    const result = settleGameRound(
      'battle-royale',
      makeSettlement({
        roundId: 'br-1',
        channelId: 'deleted-channel',
        finishedAt: '2026-12-09T20:00:00.000Z',
        participants: [
          { userId: 'a', place: 1, score: 500, xp: 200, outcome: 'completed', team: 1 },
          { userId: 'b', place: 10, score: -5, xp: 15, outcome: 'completed', team: 2 },
          { userId: 'c', place: null, score: null, xp: 0, outcome: 'unranked', team: null },
        ],
      }),
      fixture.db,
    );

    expect(result.status).toBe('credited');
    expect(result.participants).toEqual([
      { userId: 'a', place: 1, team: 1, score: 500, xp: 200, outcome: 'completed' },
      { userId: 'b', place: 10, team: 2, score: -5, xp: 15, outcome: 'completed' },
      { userId: 'c', place: null, team: null, score: null, xp: 0, outcome: 'unranked' },
    ]);

    const storedRound = fixture.db.select().from(schema.gameRoundResults).get();
    expect(storedRound?.channelId).toBeNull();
    expect(storedRound?.finishedAt).toBe(Date.parse('2026-12-09T20:00:00.000Z'));
  });

  it('rolls back atomically on SQLite failure and succeeds on retry', () => {
    fixture.sqlite.exec(
      "CREATE TRIGGER fail_game BEFORE INSERT ON game_round_participants WHEN NEW.user_id = 'b' BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
    );
    expect(() => settleGameRound('juno', makeSettlement(), fixture.db)).toThrow('injected failure');
    expect(fixture.db.select().from(schema.gameRoundResults).all()).toEqual([]);
    expect(fixture.db.select().from(schema.gamePlayerStats).all()).toEqual([]);

    fixture.sqlite.exec('DROP TRIGGER fail_game');
    expect(settleGameRound('juno', makeSettlement(), fixture.db).status).toBe('credited');
  });

  it('rejects invalid generic invariants without writing any rows', () => {
    // Invalid gameId
    expect(() => settleGameRound('../evil', makeSettlement(), fixture.db)).toThrow(GameProgressionError);
    expect(() => settleGameRound('UPPER', makeSettlement(), fixture.db)).toThrow(GameProgressionError);

    // Empty roundId / invalid scoringVersion / empty participants
    expect(() => settleGameRound('juno', makeSettlement({ roundId: '   ' }), fixture.db)).toThrow(GameProgressionError);
    expect(() => settleGameRound('juno', makeSettlement({ scoringVersion: 0 }), fixture.db)).toThrow(GameProgressionError);
    expect(() => settleGameRound('juno', makeSettlement({ scoringVersion: 1.5 }), fixture.db)).toThrow(GameProgressionError);
    expect(() => settleGameRound('juno', makeSettlement({ participants: [] }), fixture.db)).toThrow(GameProgressionError);

    // Negative XP
    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({
          participants: [{ userId: 'a', place: 1, score: 0, xp: -1, outcome: 'completed' }],
        }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);

    // Non-integer XP
    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({
          participants: [{ userId: 'a', place: 1, score: 0, xp: 12.5, outcome: 'completed' }],
        }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);

    // place < 1
    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({
          participants: [{ userId: 'a', place: 0, score: 0, xp: 10, outcome: 'completed' }],
        }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);

    // Duplicate userIds
    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({
          participants: [
            { userId: 'a', place: 1, score: 0, xp: 10, outcome: 'completed' },
            { userId: 'a', place: 2, score: 1, xp: 5, outcome: 'completed' },
          ],
        }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);

    // Abandoned/unranked with non-zero XP or non-null place
    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({
          participants: [{ userId: 'a', place: null, score: null, xp: 5, outcome: 'abandoned' }],
        }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);
    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({
          participants: [{ userId: 'a', place: 1, score: null, xp: 0, outcome: 'unranked' }],
        }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);

    expect(fixture.db.select().from(schema.gameRoundResults).all()).toEqual([]);
    expect(fixture.db.select().from(schema.gamePlayerStats).all()).toEqual([]);
  });

  it('rejects bot users, deleted users, unknown users, and non-members of the space', () => {
    fixture.db
      .insert(schema.users)
      .values({ id: 'bot-1', username: 'bot1', passwordHash: 'x', isBot: 1, createdAt: 1 })
      .run();
    fixture.db.insert(schema.spaceMembers).values({ spaceId: 'space', userId: 'bot-1', joinedAt: 1 }).run();

    fixture.db
      .insert(schema.users)
      .values({ id: 'outsider', username: 'outsider', passwordHash: 'x', createdAt: 1 })
      .run();

    fixture.db.update(schema.users).set({ isDeleted: 1 }).where(eq(schema.users.id, 'd')).run();

    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({
          roundId: 'bot-round',
          participants: [
            { userId: 'a', place: 1, score: 0, xp: 100, outcome: 'completed' },
            { userId: 'bot-1', place: 2, score: 5, xp: 50, outcome: 'completed' },
          ],
        }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);

    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({
          roundId: 'deleted-round',
          participants: [
            { userId: 'a', place: 1, score: 0, xp: 100, outcome: 'completed' },
            { userId: 'd', place: 2, score: 5, xp: 50, outcome: 'completed' },
          ],
        }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);

    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({
          roundId: 'outsider-round',
          participants: [{ userId: 'outsider', place: 1, score: 0, xp: 100, outcome: 'completed' }],
        }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);

    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({
          roundId: 'ghost-round',
          participants: [{ userId: 'does-not-exist', place: 1, score: 0, xp: 100, outcome: 'completed' }],
        }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);

    expect(fixture.db.select().from(schema.gameRoundResults).all()).toEqual([]);
    expect(fixture.db.select().from(schema.gamePlayerStats).all()).toEqual([]);
  });

  it('rejects roundId reuse across different spaces for the same game', () => {
    settleGameRound('juno', makeSettlement({ roundId: 'shared-id', spaceId: 'space' }), fixture.db);
    expect(() =>
      settleGameRound(
        'juno',
        makeSettlement({ roundId: 'shared-id', spaceId: 'other', channelId: null }),
        fixture.db,
      ),
    ).toThrow(GameProgressionError);
  });
});

describe('multi-game isolation & SQL ranking', () => {
  it('isolates stats and rankings between different gameIds in the same space', () => {
    // Same roundId in two different games must not collide.
    settleGameRound(
      'juno',
      makeSettlement({
        roundId: 'r-1',
        participants: [
          { userId: 'a', place: 1, score: 0, xp: 200, outcome: 'completed' },
          { userId: 'b', place: 2, score: 5, xp: 100, outcome: 'completed' },
        ],
      }),
      fixture.db,
    );

    settleGameRound(
      'chess',
      makeSettlement({
        roundId: 'r-1',
        participants: [
          { userId: 'b', place: 1, score: 1, xp: 300, outcome: 'completed' },
          { userId: 'c', place: 2, score: 0, xp: 150, outcome: 'completed' },
        ],
      }),
      fixture.db,
    );

    const junoRanking = readGameRanking('juno', 'space', 'a', { limit: 10, offset: 0 }, fixture.db);
    expect(junoRanking.gameId).toBe('juno');
    expect(junoRanking.total).toBe(2);
    expect(junoRanking.entries.map((e) => [e.user.id, e.rank, e.totalXp, e.wins])).toEqual([
      ['a', 1, 200, 1],
      ['b', 2, 100, 0],
    ]);

    const chessRanking = readGameRanking('chess', 'space', 'a', { limit: 10, offset: 0 }, fixture.db);
    expect(chessRanking.gameId).toBe('chess');
    expect(chessRanking.total).toBe(2);
    expect(chessRanking.entries.map((e) => [e.user.id, e.rank, e.totalXp, e.wins])).toEqual([
      ['b', 1, 300, 1],
      ['c', 2, 150, 0],
    ]);
    // 'a' has 0 rounds in chess, so me.rank is null.
    expect(chessRanking.me).toMatchObject({
      rank: null,
      totalXp: 0,
      wins: 0,
      completedRounds: 0,
    });
  });

  it('computes SQL RANK() ties, tie-breakers (wins DESC, userId ASC), pagination, and off-page me', () => {
    // Round 1: b wins (100 XP, 1 win), a gets 50 XP (0 wins), c gets 50 XP (0 wins)
    settleGameRound(
      'juno',
      makeSettlement({
        roundId: 'tie-1',
        participants: [
          { userId: 'b', place: 1, score: 0, xp: 100, outcome: 'completed' },
          { userId: 'a', place: 2, score: 2, xp: 50, outcome: 'completed' },
          { userId: 'c', place: 3, score: 4, xp: 50, outcome: 'completed' },
          { userId: 'd', place: 4, score: 8, xp: 20, outcome: 'completed' },
        ],
      }),
      fixture.db,
    );
    // Round 2: a gets 50 XP (0 wins, total 100 XP, 0 wins) -> tied in XP with b (100 XP, 1 win)!
    // Tie-break order: b (100 XP, 1 win, rank 1), a (100 XP, 0 wins, rank 1), c (50 XP, rank 3), d (20 XP, rank 4)
    settleGameRound(
      'juno',
      makeSettlement({
        roundId: 'tie-2',
        participants: [{ userId: 'a', place: 2, score: 1, xp: 50, outcome: 'completed' }],
      }),
      fixture.db,
    );

    const page1 = readGameRanking('juno', 'space', 'd', { limit: 2, offset: 0 }, fixture.db);
    expect(page1.total).toBe(4);
    expect(page1.entries.map((e) => ({ id: e.user.id, rank: e.rank, xp: e.totalXp, wins: e.wins }))).toEqual([
      { id: 'b', rank: 1, xp: 100, wins: 1 },
      { id: 'a', rank: 1, xp: 100, wins: 0 },
    ]);
    // Off-page viewer 'd' still receives accurate rank 4.
    expect(page1.me).toMatchObject({ rank: 4, totalXp: 20, wins: 0, completedRounds: 1 });

    const page2 = readGameRanking('juno', 'space', 'd', { limit: 2, offset: 2 }, fixture.db);
    expect(page2.entries.map((e) => ({ id: e.user.id, rank: e.rank, xp: e.totalXp }))).toEqual([
      { id: 'c', rank: 3, xp: 50 },
      { id: 'd', rank: 4, xp: 20 },
    ]);
  });

  it('excludes banned members from ranking and rejects non-member viewers', () => {
    settleGameRound(
      'juno',
      makeSettlement({
        roundId: 'ban-1',
        participants: [
          { userId: 'a', place: 1, score: 0, xp: 200, outcome: 'completed' },
          { userId: 'b', place: 2, score: 3, xp: 100, outcome: 'completed' },
        ],
      }),
      fixture.db,
    );

    fixture.db.insert(schema.bans).values({ spaceId: 'space', userId: 'a', createdAt: 1 }).run();

    const ranking = readGameRanking('juno', 'space', 'b', { limit: 10, offset: 0 }, fixture.db);
    expect(ranking.total).toBe(1);
    expect(ranking.entries.map((e) => [e.user.id, e.rank])).toEqual([['b', 1]]);

    expect(() => readGameRanking('juno', 'space', 'a', { limit: 10, offset: 0 }, fixture.db)).toThrow(
      GameProgressionError,
    );
  });
});

describe('getSanitizedSpaceProfiles', () => {
  it('returns sanitized profiles with space nicknames and anonymizes deleted users', () => {
    fixture.db
      .update(schema.spaceMembers)
      .set({ nickname: 'Ace' })
      .where(eq(schema.spaceMembers.userId, 'a'))
      .run();
    fixture.db
      .update(schema.users)
      .set({ avatarColor: 'mint' })
      .where(eq(schema.users.id, 'a'))
      .run();
    fixture.db.update(schema.users).set({ isDeleted: 1 }).where(eq(schema.users.id, 'b')).run();

    const profiles = getSanitizedSpaceProfiles('space', ['a', 'b', 'missing'], fixture.db);
    expect(profiles).toEqual({
      a: {
        userId: 'a',
        username: 'a',
        displayName: 'A',
        nickname: 'Ace',
        avatarUrl: '/api/uploads/a.webp',
        avatarColor: 'mint',
      },
      b: {
        userId: 'b',
        username: 'Deleted User',
        displayName: 'Deleted User',
        nickname: null,
        avatarUrl: null,
        avatarColor: '',
      },
    });
  });
});

describe('tombstoneUser generic game cleanup', () => {
  it('erases game_round_participants and game_player_stats across all gameIds while keeping game_round_results', () => {
    settleGameRound(
      'juno',
      makeSettlement({
        roundId: 'r-juno',
        participants: [
          { userId: 'a', place: 1, score: 0, xp: 150, outcome: 'completed' },
          { userId: 'b', place: 2, score: 3, xp: 75, outcome: 'completed' },
        ],
      }),
      fixture.db,
    );
    settleGameRound(
      'chess',
      makeSettlement({
        roundId: 'r-chess',
        participants: [
          { userId: 'b', place: 1, score: 1, xp: 200, outcome: 'completed' },
          { userId: 'c', place: 2, score: 0, xp: 50, outcome: 'completed' },
        ],
      }),
      fixture.db,
    );

    tombstoneUser('b', { purgeContent: false });

    expect(
      fixture.db.select().from(schema.gamePlayerStats).where(eq(schema.gamePlayerStats.userId, 'b')).all(),
    ).toEqual([]);
    expect(
      fixture.db.select().from(schema.gameRoundParticipants).where(eq(schema.gameRoundParticipants.userId, 'b')).all(),
    ).toEqual([]);
    // Non-personal round dedup keys remain for both games.
    expect(fixture.db.select().from(schema.gameRoundResults).all()).toHaveLength(2);
    // Other players' stats remain untouched.
    expect(
      fixture.db.select().from(schema.gamePlayerStats).where(eq(schema.gamePlayerStats.userId, 'a')).get()?.totalXp,
    ).toBe(150);
    expect(
      fixture.db.select().from(schema.gamePlayerStats).where(eq(schema.gamePlayerStats.userId, 'c')).get()?.totalXp,
    ).toBe(50);

    // Retrying an already-settled round after erasure must never recreate 'b'.
    const retried = settleGameRound(
      'juno',
      makeSettlement({
        roundId: 'r-juno',
        participants: [
          { userId: 'a', place: 1, score: 0, xp: 150, outcome: 'completed' },
          { userId: 'b', place: 2, score: 3, xp: 75, outcome: 'completed' },
        ],
      }),
      fixture.db,
    );
    expect(retried.participants.some((p) => p.userId === 'b')).toBe(false);
    expect(
      fixture.db.select().from(schema.gamePlayerStats).where(eq(schema.gamePlayerStats.userId, 'b')).all(),
    ).toEqual([]);
  });
});
