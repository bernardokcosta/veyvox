import type { ErrorCode } from '@veyvox/shared/src/errors.js';

// The contract itself is one file that game authors can copy: packages/shared/src/gamePluginApi.ts
export type {
  GameHostContext,
  GameHostLogger,
  GamePluginFactory,
  VeyvoxGameServerPlugin,
} from '@veyvox/shared/src/games.js';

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
