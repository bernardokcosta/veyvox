/**
 * Where the call hands over the data packets that belong to a game.
 *
 * `useLiveKit` sends every packet with a game topic here before it looks for
 * its own signals, and `GameRealtimeChannel` picks up those of its room. A
 * packet nobody listens for is dropped: voice must never parse one.
 */

const TOPIC_PREFIX = 'game:';

export interface GameDataPacket {
  topic: string;
  /** The sender's LiveKit identity, from the SFU and not from the payload. */
  identity: string;
  payload: Uint8Array;
  reliable: boolean;
  /** `sharedNow()` on arrival, only while `gamePerf` measures. */
  receivedAt?: number;
}

type GameDataListener = (packet: GameDataPacket) => void;

const listeners = new Set<GameDataListener>();

export function gameTopic(gameId: string, roomId: string): string {
  return `${TOPIC_PREFIX}${gameId}:${roomId}`;
}

export function isGameTopic(topic: string | undefined): topic is string {
  return topic !== undefined && topic.startsWith(TOPIC_PREFIX);
}

export function dispatchGameData(packet: GameDataPacket): void {
  for (const listener of listeners) listener(packet);
}

export function onGameData(listener: GameDataListener): () => void {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}
