import type { ErrorCode } from '@veyvox/shared/src/errors.js';
import type {
  GameRankingPage,
  GameRoomSummary,
  GameRoundSettlementInput,
  SanitizedGameProfile,
} from '@veyvox/shared/src/games.js';
import type { SettledGameRound } from './gameProgression.js';

export class GamePluginError extends Error {
  readonly code: ErrorCode;
  readonly statusCode: number;

  constructor(code: ErrorCode, message: string, statusCode = 400) {
    super(message);
    this.name = 'GamePluginError';
    this.code = code;
    this.statusCode = statusCode;
  }
}

export interface GameHostLogger {
  info(message: string, meta?: Record<string, unknown>): void;
  warn(message: string, meta?: Record<string, unknown>): void;
  error(message: string, meta?: Record<string, unknown>): void;
}

export interface GameHostProgression {
  settleRound(input: GameRoundSettlementInput): SettledGameRound;
  readRanking(
    spaceId: string,
    viewerUserId: string,
    page: { limit: number; offset: number },
  ): GameRankingPage;
}

export interface GameHostContext {
  gameId: string;
  version: string;
  getChannelSpaceId(channelId: string): string | null;
  isUserInVoice(channelId: string, userId: string): boolean;
  notifyChannel(channelId: string, roomId: string, roomListChanged?: boolean): void;
  getProfiles(spaceId: string, userIds: string[]): Record<string, SanitizedGameProfile>;
  progression: GameHostProgression;
  log: GameHostLogger;
}

export interface VeyvoxGameServerPlugin {
  createRoom(
    channelId: string,
    userId: string,
    body: unknown,
    query: Record<string, string>,
  ): { roomId: string; result: unknown };
  getState(
    roomId: string,
    channelId: string,
    userId: string,
    query: Record<string, string>,
  ): unknown;
  handleCommand(
    roomId: string,
    channelId: string,
    userId: string,
    body: unknown,
    query: Record<string, string>,
  ): unknown;
  listRooms(channelId: string): GameRoomSummary[];
  hasActiveRooms?(): boolean;
  tick(): void;
  dispose(): void;
}

export type GamePluginFactory = (host: GameHostContext) => VeyvoxGameServerPlugin;
