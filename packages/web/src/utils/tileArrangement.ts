import type { ChannelGameRoom } from '@veyvox/shared/src/games';
import type { GridTile } from '../hooks/useLiveKit';

/** Everything the call surface shows as a tile: people, screen shares and the channel's game rooms. */
export type MosaicTile =
  | GridTile
  | { kind: 'game-room'; key: string; room: ChannelGameRoom }
  | { kind: 'game-stage'; key: string };

/**
 * How the call surface lays its tiles out:
 * - `grid` (default): every tile the same size;
 * - `stage`: the tiles the user picked large, the others in a strip below;
 * - `stage-side`: the same with the strip on the right.
 */
export type VoiceLayout = 'grid' | 'stage' | 'stage-side';

/** In the order the layout menu offers them. */
export const VOICE_LAYOUTS: readonly VoiceLayout[] = ['grid', 'stage', 'stage-side'];

/**
 * Where the user put the tiles of the current call. Keys are `MosaicTile.key`,
 * mostly built on LiveKit identities, so they only mean something inside one room.
 */
export interface TileArrangement {
  /** Empty until the user moves a tile: tiles then keep the room's own order. */
  tileOrder: string[];
  /** Tiles shown large on the stage. Null until the user picks them: see `resolveStagedKeys`. */
  stagedTiles: string[] | null;
}

export const EMPTY_ARRANGEMENT: Readonly<TileArrangement> = Object.freeze({
  tileOrder: [],
  stagedTiles: null,
});

/** How many tiles the stage holds before the user has picked any. */
export const DEFAULT_STAGE_SIZE = 3;

/** The key of the other tile the same participant can have (camera or avatar, and screen share). */
function counterpartKey(tile: MosaicTile): string | null {
  if (tile.kind !== 'user' && tile.kind !== 'stream') return null;
  const { identity } = tile.participant;
  return tile.kind === 'stream' ? identity : `${identity}:stream`;
}

/**
 * `tiles` in the user's order. A tile the order does not name sits next to its
 * participant's other tile when that one is placed (a share that just started
 * stays with its sharer), and at the end otherwise (someone who just joined).
 */
export function orderTiles(tiles: MosaicTile[], tileOrder: string[]): MosaicTile[] {
  if (tileOrder.length === 0) return tiles;
  const positions = new Map(tileOrder.map((key, index) => [key, index]));
  const rank = (tile: MosaicTile): number => {
    const own = positions.get(tile.key);
    if (own !== undefined) return own;
    const counterpart = counterpartKey(tile);
    const beside = counterpart === null ? undefined : positions.get(counterpart);
    if (beside === undefined) return tileOrder.length;
    return tile.kind === 'stream' ? beside + 0.5 : beside - 0.5;
  };
  return [...tiles].sort((a, b) => rank(a) - rank(b));
}

function defaultStagePriority(tile: MosaicTile): number {
  if (tile.kind !== 'user') return 0;
  return tile.videoTrack ? 1 : 2;
}

/**
 * Which of `tiles` (in display order) are on the stage.
 *
 * Until the user picks, or once every tile they picked has left the call, it is
 * the first `DEFAULT_STAGE_SIZE`: screen shares and games, then cameras, then everyone
 * else. An empty pick is the user's own doing and stays empty. A tile also
 * takes the place its participant's other tile had when that one is gone, so
 * a sharer who stops sharing keeps their spot.
 */
export function resolveStagedKeys(tiles: MosaicTile[], stagedTiles: string[] | null): Set<string> {
  if (stagedTiles !== null) {
    const picked = new Set(stagedTiles);
    const present = new Set(tiles.map((tile) => tile.key));
    const staged = tiles.filter((tile) => {
      if (picked.has(tile.key)) return true;
      const counterpart = counterpartKey(tile);
      return counterpart !== null && picked.has(counterpart) && !present.has(counterpart);
    });
    if (staged.length > 0 || stagedTiles.length === 0) {
      return new Set(staged.map((tile) => tile.key));
    }
  }
  return new Set(
    [...tiles]
      .sort((a, b) => defaultStagePriority(a) - defaultStagePriority(b))
      .slice(0, DEFAULT_STAGE_SIZE)
      .map((tile) => tile.key),
  );
}

/** The two tiles trade places. `tiles` is what is on screen, in display order. */
export function swapTileOrder(tiles: MosaicTile[], a: string, b: string): string[] {
  return tiles.map(({ key }) => (key === a ? b : key === b ? a : key));
}

/** `swapTileOrder` on the stage: across the stage and the strip, the tiles trade sizes too. */
export function swapTiles(tiles: MosaicTile[], stagedTiles: string[] | null, a: string, b: string): TileArrangement {
  const staged = resolveStagedKeys(tiles, stagedTiles);
  const trade = (key: string) => (key === a ? b : key === b ? a : key);
  return {
    tileOrder: swapTileOrder(tiles, a, b),
    stagedTiles: [...staged].map((key) => (staged.has(a) !== staged.has(b) ? trade(key) : key)),
  };
}

/** Puts a tile on the stage or back in the strip, after the tiles already there. */
export function moveTile(
  tiles: MosaicTile[],
  stagedTiles: string[] | null,
  key: string,
  target: 'stage' | 'strip',
): TileArrangement {
  const staged = resolveStagedKeys(tiles, stagedTiles);
  staged.delete(key);
  if (target === 'stage') staged.add(key);
  return {
    tileOrder: [...tiles.map((tile) => tile.key).filter((other) => other !== key), key],
    stagedTiles: [...staged],
  };
}
