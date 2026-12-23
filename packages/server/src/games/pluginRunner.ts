import { pathToFileURL } from 'node:url';
import type { GameRoomSummary } from '@veyvox/shared/src/games.js';
import type { GameHostContext, GamePluginFactory, VeyvoxGameServerPlugin } from './pluginTypes.js';

/** What the manager needs to know about a running plugin version once a second. */
export interface PluginStatus {
  /** `hasActiveRooms()`, or null when the plugin does not implement it. */
  active: boolean | null;
  /** Open room ids per asked channel; a channel whose listing failed is absent. */
  rooms: Record<string, string[]>;
  /** Message of an error thrown by `tick()`; the plugin keeps running. */
  tickError?: string;
}

/**
 * One running plugin version. The manager only talks to plugins through this,
 * so where the code runs is a detail of the implementation.
 */
export interface PluginRunner {
  /** False when stopping and starting again would leak (an imported module is never freed). */
  readonly stopWhenIdle: boolean;
  createRoom(
    channelId: string,
    userId: string,
    body: unknown,
    query: Record<string, string>,
  ): Promise<{ roomId: string; result: unknown }>;
  getState(roomId: string, channelId: string, userId: string, query: Record<string, string>): Promise<unknown>;
  handleCommand(
    roomId: string,
    channelId: string,
    userId: string,
    body: unknown,
    query: Record<string, string>,
  ): Promise<unknown>;
  listRooms(channelId: string): Promise<GameRoomSummary[]>;
  /** Runs the plugin's `tick()` when asked to, then reports its rooms. */
  status(channelIds: string[], runTick: boolean): Promise<PluginStatus>;
  /** Resolves once the plugin is gone. Never rejects. */
  dispose(): Promise<void>;
}

export interface PluginStartSpec {
  gameId: string;
  version: string;
  /** Absolute path of the extracted version. */
  dir: string;
  /** Absolute path of `entry.server` inside `dir`. */
  serverPath: string;
  host: GameHostContext;
  /** Called once if the plugin stops without `dispose()`. */
  onExit: (reason: string) => void;
}

function isValidPluginInstance(value: unknown): value is VeyvoxGameServerPlugin {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return ['createRoom', 'getState', 'handleCommand', 'listRooms', 'tick', 'dispose'].every(
    (method) => typeof candidate[method] === 'function',
  );
}

function readStatus(plugin: VeyvoxGameServerPlugin, channelIds: string[], runTick: boolean): PluginStatus {
  const status: PluginStatus = { active: null, rooms: {} };
  if (runTick) {
    try {
      plugin.tick();
    } catch (err) {
      status.tickError = err instanceof Error ? err.message : String(err);
    }
  }
  for (const channelId of channelIds) {
    try {
      status.rooms[channelId] = plugin.listRooms(channelId).map((room) => room.roomId);
    } catch {
      // Left out: the manager keeps the rooms it knows for this channel.
    }
  }
  if (typeof plugin.hasActiveRooms === 'function') {
    try {
      status.active = plugin.hasActiveRooms() === true;
    } catch {
      // Unknown: the manager falls back to the rooms it tracks itself.
    }
  }
  return status;
}

/** Runs the plugin inside this process, with no containment at all. */
export async function startInlinePlugin(spec: PluginStartSpec): Promise<PluginRunner> {
  const moduleUrl = `${pathToFileURL(spec.serverPath).href}?v=${encodeURIComponent(spec.version)}&t=${Date.now()}`;
  const imported: unknown = await import(moduleUrl);
  const factory = (imported as Record<string, unknown>).createGamePlugin;
  if (typeof factory !== 'function') {
    throw new Error(`Plugin "${spec.gameId}" server module must export createGamePlugin(host)`);
  }
  const plugin: unknown = (factory as GamePluginFactory)(spec.host);
  if (!isValidPluginInstance(plugin)) {
    throw new Error(`Plugin "${spec.gameId}" createGamePlugin(host) returned an invalid plugin interface`);
  }

  return {
    stopWhenIdle: false,
    createRoom: async (...args) => plugin.createRoom(...args),
    getState: async (...args) => plugin.getState(...args),
    handleCommand: async (...args) => plugin.handleCommand(...args),
    listRooms: async (channelId) => plugin.listRooms(channelId),
    status: async (channelIds, runTick) => readStatus(plugin, channelIds, runTick),
    dispose: async () => {
      try {
        plugin.dispose();
      } catch (err) {
        spec.host.log.warn(`Plugin dispose failed for "${spec.gameId}" v${spec.version}`, {
          gameId: spec.gameId,
          version: spec.version,
          error: err instanceof Error ? err.message : String(err),
        });
      }
    },
  };
}
