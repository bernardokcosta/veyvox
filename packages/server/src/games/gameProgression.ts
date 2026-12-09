import { and, asc, desc, eq, gt, inArray, notExists, sql } from 'drizzle-orm';
import {
  GAME_ID_PATTERN,
  type GameRankingPage,
  type GameRoundOutcome,
  type GameRoundSettlementInput,
  type SanitizedGameProfile,
} from '@veyvox/shared/src/games.js';
import { getDb, schema, type DB, type DBHandle } from '../db/index.js';
import { sanitizeUser } from '../utils/sanitize.js';

const VALID_OUTCOMES = new Set<GameRoundOutcome>(['completed', 'abandoned', 'unranked']);

export class GameProgressionError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'GameProgressionError';
  }
}

export interface SettledGameParticipant {
  userId: string;
  place: number | null;
  team: number | null;
  score: number | null;
  xp: number;
  outcome: GameRoundOutcome;
}

export interface SettledGameRound {
  roundId: string;
  status: 'credited';
  participants: SettledGameParticipant[];
}

function assertValidGameId(gameId: string): void {
  if (typeof gameId !== 'string' || !GAME_ID_PATTERN.test(gameId)) {
    throw new GameProgressionError('Invalid gameId');
  }
}

function resolveFinishedAt(finishedAt: string | number | undefined): number {
  if (finishedAt === undefined) {
    return Date.now();
  }
  if (typeof finishedAt === 'number') {
    if (!Number.isSafeInteger(finishedAt) || finishedAt < 0) {
      throw new GameProgressionError('Invalid finishedAt timestamp');
    }
    return finishedAt;
  }
  if (typeof finishedAt === 'string') {
    const parsed = Date.parse(finishedAt);
    if (!Number.isFinite(parsed) || parsed < 0) {
      throw new GameProgressionError('Invalid finishedAt timestamp');
    }
    return Math.trunc(parsed);
  }
  throw new GameProgressionError('Invalid finishedAt timestamp');
}

function resolveAvatarUrl(avatar: string | null): string | null {
  if (!avatar) return null;
  if (avatar.startsWith('http://') || avatar.startsWith('https://') || avatar.startsWith('/')) {
    return avatar;
  }
  return `/api/uploads/${avatar}`;
}

function storedSettledRound(db: DBHandle, gameId: string, roundId: string): SettledGameRound {
  const rows = db
    .select({ award: schema.gameRoundParticipants })
    .from(schema.gameRoundParticipants)
    .innerJoin(schema.users, eq(schema.users.id, schema.gameRoundParticipants.userId))
    .where(
      and(
        eq(schema.gameRoundParticipants.gameId, gameId),
        eq(schema.gameRoundParticipants.roundId, roundId),
        eq(schema.users.isDeleted, 0),
      ),
    )
    .orderBy(
      sql`${schema.gameRoundParticipants.place} IS NULL`,
      asc(schema.gameRoundParticipants.place),
      asc(schema.gameRoundParticipants.userId),
    )
    .all();

  return {
    roundId,
    status: 'credited',
    participants: rows.map(({ award }) => ({
      userId: award.userId,
      place: award.place,
      team: award.team ?? null,
      score: award.score,
      xp: award.xp,
      outcome: award.outcome,
    })),
  };
}

/**
 * Atomically settles a game round for a given `gameId`.
 * Validates generic invariants only; game-specific scoring formulas live in each plugin.
 * Repeating with the same `(gameId, roundId)` returns the stored awards idempotently.
 */
export function settleGameRound(
  gameId: string,
  input: GameRoundSettlementInput,
  database?: DB,
): SettledGameRound {
  assertValidGameId(gameId);

  if (typeof input.roundId !== 'string' || input.roundId.trim().length === 0) {
    throw new GameProgressionError('Invalid roundId');
  }
  if (typeof input.spaceId !== 'string' || input.spaceId.trim().length === 0) {
    throw new GameProgressionError('Invalid spaceId');
  }

  const scoringVersion = input.scoringVersion ?? 1;
  if (typeof scoringVersion !== 'number' || !Number.isSafeInteger(scoringVersion) || scoringVersion < 1) {
    throw new GameProgressionError('Invalid scoringVersion');
  }

  const finishedAt = resolveFinishedAt(input.finishedAt);

  if (!Array.isArray(input.participants) || input.participants.length === 0) {
    throw new GameProgressionError('Participants must be a non-empty array');
  }

  const seenUserIds = new Set<string>();
  const normalizedParticipants: SettledGameParticipant[] = [];

  for (const participant of input.participants) {
    if (typeof participant.userId !== 'string' || participant.userId.trim().length === 0) {
      throw new GameProgressionError('Invalid participant userId');
    }
    if (seenUserIds.has(participant.userId)) {
      throw new GameProgressionError(`Duplicate participant userId: ${participant.userId}`);
    }
    seenUserIds.add(participant.userId);

    if (!VALID_OUTCOMES.has(participant.outcome)) {
      throw new GameProgressionError('Invalid participant outcome');
    }
    if (typeof participant.xp !== 'number' || !Number.isSafeInteger(participant.xp) || participant.xp < 0) {
      throw new GameProgressionError('Invalid participant xp');
    }
    if (
      participant.place !== null &&
      (typeof participant.place !== 'number' || !Number.isSafeInteger(participant.place) || participant.place < 1)
    ) {
      throw new GameProgressionError('Invalid participant place');
    }
    if (
      participant.score !== null &&
      (typeof participant.score !== 'number' || !Number.isSafeInteger(participant.score))
    ) {
      throw new GameProgressionError('Invalid participant score');
    }

    const team = participant.team ?? null;
    if (team !== null && (typeof team !== 'number' || !Number.isSafeInteger(team))) {
      throw new GameProgressionError('Invalid participant team');
    }

    if (
      (participant.outcome === 'abandoned' || participant.outcome === 'unranked') &&
      (participant.xp !== 0 || participant.place !== null)
    ) {
      throw new GameProgressionError('Abandoned or unranked participants must have xp === 0 and place === null');
    }

    normalizedParticipants.push({
      userId: participant.userId,
      place: participant.place,
      team,
      score: participant.score,
      xp: participant.xp,
      outcome: participant.outcome,
    });
  }

  const db = database ?? getDb();
  return db.transaction(
    (tx) => {
      const existing = tx
        .select()
        .from(schema.gameRoundResults)
        .where(and(eq(schema.gameRoundResults.gameId, gameId), eq(schema.gameRoundResults.roundId, input.roundId)))
        .get();

      if (existing) {
        if (existing.spaceId !== input.spaceId) {
          throw new GameProgressionError('Game round belongs to another space');
        }
        return storedSettledRound(tx, gameId, input.roundId);
      }

      const space = tx
        .select({ id: schema.spaces.id })
        .from(schema.spaces)
        .where(eq(schema.spaces.id, input.spaceId))
        .get();
      if (!space) {
        throw new GameProgressionError('Space not found');
      }

      const channel = input.channelId
        ? tx.select().from(schema.channels).where(eq(schema.channels.id, input.channelId)).get()
        : undefined;
      if (channel && channel.spaceId !== input.spaceId) {
        throw new GameProgressionError('Channel belongs to another space');
      }

      const userIds = normalizedParticipants.map((p) => p.userId);
      const eligibleMembers = tx
        .select({
          userId: schema.users.id,
          isDeleted: schema.users.isDeleted,
          isBot: schema.users.isBot,
        })
        .from(schema.users)
        .innerJoin(
          schema.spaceMembers,
          and(eq(schema.spaceMembers.userId, schema.users.id), eq(schema.spaceMembers.spaceId, input.spaceId)),
        )
        .where(inArray(schema.users.id, userIds))
        .all();

      const memberById = new Map(eligibleMembers.map((m) => [m.userId, m]));
      for (const participant of normalizedParticipants) {
        const member = memberById.get(participant.userId);
        if (!member || member.isDeleted !== 0 || member.isBot !== 0) {
          throw new GameProgressionError(`Participant is not an eligible human space member: ${participant.userId}`);
        }
      }

      tx.insert(schema.gameRoundResults)
        .values({
          gameId,
          roundId: input.roundId,
          spaceId: input.spaceId,
          channelId: channel?.id ?? null,
          finishedAt,
          scoringVersion,
        })
        .run();

      for (const participant of normalizedParticipants) {
        tx.insert(schema.gameRoundParticipants)
          .values({
            gameId,
            roundId: input.roundId,
            userId: participant.userId,
            place: participant.place,
            team: participant.team,
            score: participant.score,
            xp: participant.xp,
            outcome: participant.outcome,
          })
          .run();

        if (participant.outcome !== 'completed') continue;

        const wins = participant.place === 1 ? 1 : 0;
        tx.insert(schema.gamePlayerStats)
          .values({
            gameId,
            spaceId: input.spaceId,
            userId: participant.userId,
            totalXp: participant.xp,
            wins,
            completedRounds: 1,
          })
          .onConflictDoUpdate({
            target: [
              schema.gamePlayerStats.gameId,
              schema.gamePlayerStats.spaceId,
              schema.gamePlayerStats.userId,
            ],
            set: {
              totalXp: sql`${schema.gamePlayerStats.totalXp} + ${participant.xp}`,
              wins: sql`${schema.gamePlayerStats.wins} + ${wins}`,
              completedRounds: sql`${schema.gamePlayerStats.completedRounds} + 1`,
            },
          })
          .run();
      }

      return storedSettledRound(tx, gameId, input.roundId);
    },
    { behavior: 'immediate' },
  );
}

/**
 * Reads paginated SQL `RANK()` standings for `(gameId, spaceId)` plus the viewer's own
 * ranking summary (`me`), even when the viewer is off-page or has 0 completed rounds.
 */
export function readGameRanking(
  gameId: string,
  spaceId: string,
  viewerUserId: string,
  page: { limit: number; offset: number },
  database?: DB,
): GameRankingPage {
  assertValidGameId(gameId);

  if (!Number.isSafeInteger(page.limit) || page.limit < 1) {
    throw new GameProgressionError('Invalid ranking limit');
  }
  if (!Number.isSafeInteger(page.offset) || page.offset < 0) {
    throw new GameProgressionError('Invalid ranking offset');
  }

  const db = database ?? getDb();
  return db.transaction((tx) => {
    const eligible = and(
      eq(schema.users.isDeleted, 0),
      eq(schema.users.isBot, 0),
      notExists(
        tx
          .select({ id: schema.bans.userId })
          .from(schema.bans)
          .where(and(eq(schema.bans.spaceId, spaceId), eq(schema.bans.userId, schema.users.id))),
      ),
    );

    const viewer = tx
      .select({ user: schema.users, nickname: schema.spaceMembers.nickname })
      .from(schema.spaceMembers)
      .innerJoin(schema.users, eq(schema.users.id, schema.spaceMembers.userId))
      .where(and(eq(schema.spaceMembers.spaceId, spaceId), eq(schema.users.id, viewerUserId), eligible))
      .get();

    if (!viewer) {
      throw new GameProgressionError('Game ranking viewer is not a current human member');
    }

    const ranked = tx
      .select({
        userId: schema.gamePlayerStats.userId,
        totalXp: schema.gamePlayerStats.totalXp,
        wins: schema.gamePlayerStats.wins,
        completedRounds: schema.gamePlayerStats.completedRounds,
        rank: sql<number>`rank() over (order by ${schema.gamePlayerStats.totalXp} desc)`.as('rank'),
      })
      .from(schema.gamePlayerStats)
      .innerJoin(schema.users, eq(schema.users.id, schema.gamePlayerStats.userId))
      .innerJoin(
        schema.spaceMembers,
        and(eq(schema.spaceMembers.userId, schema.users.id), eq(schema.spaceMembers.spaceId, spaceId)),
      )
      .where(
        and(
          eq(schema.gamePlayerStats.gameId, gameId),
          eq(schema.gamePlayerStats.spaceId, spaceId),
          gt(schema.gamePlayerStats.completedRounds, 0),
          eligible,
        ),
      )
      .as('ranked');

    const entries = tx
      .select({
        stats: {
          rank: ranked.rank,
          totalXp: ranked.totalXp,
          wins: ranked.wins,
          completedRounds: ranked.completedRounds,
        },
        user: schema.users,
        nickname: schema.spaceMembers.nickname,
      })
      .from(ranked)
      .innerJoin(schema.users, eq(schema.users.id, ranked.userId))
      .innerJoin(
        schema.spaceMembers,
        and(eq(schema.spaceMembers.userId, ranked.userId), eq(schema.spaceMembers.spaceId, spaceId)),
      )
      .orderBy(desc(ranked.totalXp), desc(ranked.wins), asc(ranked.userId))
      .limit(page.limit)
      .offset(page.offset)
      .all()
      .map(({ stats, user, nickname }) => ({
        user: sanitizeUser(user),
        nickname,
        rank: stats.rank,
        totalXp: stats.totalXp,
        wins: stats.wins,
        completedRounds: stats.completedRounds,
      }));

    const total = tx.select({ value: sql<number>`count(*)` }).from(ranked).get()?.value ?? 0;
    const own = tx.select().from(ranked).where(eq(ranked.userId, viewerUserId)).get();

    return {
      gameId,
      spaceId,
      limit: page.limit,
      offset: page.offset,
      total,
      entries,
      me: {
        user: sanitizeUser(viewer.user),
        nickname: viewer.nickname,
        rank: own?.rank ?? null,
        totalXp: own?.totalXp ?? 0,
        wins: own?.wins ?? 0,
        completedRounds: own?.completedRounds ?? 0,
      },
    };
  });
}

/**
 * Returns sanitized current platform profiles and space nicknames for the requested user IDs.
 * Deleted users are anonymized; unknown user IDs are omitted.
 */
export function getSanitizedSpaceProfiles(
  spaceId: string,
  userIds: string[],
  database?: DB,
): Record<string, SanitizedGameProfile> {
  const uniqueIds = [...new Set(userIds.filter((id) => typeof id === 'string' && id.length > 0))];
  if (uniqueIds.length === 0) {
    return {};
  }

  const db = database ?? getDb();
  const rows = db
    .select({
      user: schema.users,
      nickname: schema.spaceMembers.nickname,
    })
    .from(schema.users)
    .leftJoin(
      schema.spaceMembers,
      and(eq(schema.spaceMembers.userId, schema.users.id), eq(schema.spaceMembers.spaceId, spaceId)),
    )
    .where(inArray(schema.users.id, uniqueIds))
    .all();

  const profiles: Record<string, SanitizedGameProfile> = {};
  for (const row of rows) {
    const sanitized = sanitizeUser(row.user);
    if (row.user.isDeleted === 1) {
      profiles[sanitized.id] = {
        userId: sanitized.id,
        username: sanitized.username,
        displayName: sanitized.username,
        nickname: null,
        avatarUrl: null,
        avatarColor: '',
      };
    } else {
      profiles[sanitized.id] = {
        userId: sanitized.id,
        username: sanitized.username,
        displayName: sanitized.displayName ?? sanitized.username,
        nickname: row.nickname ?? null,
        avatarUrl: resolveAvatarUrl(sanitized.avatar),
        avatarColor: sanitized.avatarColor ?? '',
      };
    }
  }

  return profiles;
}
