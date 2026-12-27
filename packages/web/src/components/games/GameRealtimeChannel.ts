import { ConnectionState, DataPacket_Kind, RoomEvent, type Room } from 'livekit-client';
import {
  GAME_REALTIME_MAX_BYTES_PER_SECOND,
  GAME_REALTIME_MAX_FAST_BYTES,
  GAME_REALTIME_MAX_MESSAGES_PER_SECOND,
  GAME_REALTIME_MAX_RELIABLE_BYTES,
  type GameRealtimeChannelKind,
  type GameRealtimeErrorCode,
  type GameRealtimePeer,
  type VeyvoxGameBridgeClientMessage,
  type VeyvoxGameBridgeHostMessage,
} from '@veyvox/shared/src/games';
import { useVoiceStore } from '../../stores/voiceStore';
import { gameTopic, onGameData, type GameDataPacket } from '../../utils/gameDataBus';
import { countWork, gamePerfEnabled, recordSample, sharedNow } from '../../utils/gamePerf';
import { createConnectionSampler, NO_SAMPLE } from '../../utils/connectionSample';
import { createShareUplinkGuard } from '../../utils/shareUplink';
import { parseIdentity } from '../../utils/liveKitIdentity';
import { getIceServers } from '../../utils/livekitInternals';
import { userDisplayName } from '../../utils/identity';
import { isVoiceRecovering } from '../../utils/voiceRecovery';
import { GameDirectLinks, readDirectSignal, type DirectSignal } from './GameDirectLinks';

/** How long a peer whose connection dropped stays listed. */
const DROPPED_PEER_MS = 15_000;
/** And one whose status says they closed the game: a re-registration may send that for a moment. */
const LEFT_PEER_MS = 1_500;
/** A newcomer's reliable messages can overtake the status that makes them a peer. */
const EARLY_MESSAGE_MS = 3_000;
const EARLY_MESSAGES_PER_SENDER = 32;
/** Reliable bytes the SDK may still hold back before more are refused. */
const MAX_WAITING_RELIABLE_BYTES = 256 * 1024;
/** Fast sends the SDK has not taken yet, such as while it first opens the channel. */
const MAX_WAITING_FAST = 16;
const ERROR_INTERVAL_MS = 1_000;
/** The queue for `fast` fills for a few milliseconds in every good call; that is not congestion. */
const CONGESTED_AFTER_MS = 50;
const STATS_INTERVAL_MS = 1_000;
const MAX_RECIPIENTS = 64;
const MAX_SIGNAL_BYTES = 14 * 1024;
/** First byte of every packet, so text arrives as text. */
const FORMAT_BINARY = 0;
const FORMAT_TEXT = 1;

type SendMessage = Extract<VeyvoxGameBridgeClientMessage, { type: 'game:realtime_send' }>;
type ChannelState = 'open' | 'reconnecting' | 'closed';

export interface GameRealtimeChannelOptions {
  gameId: string;
  roomId: string;
  channelId: string;
  selfId: string;
  /** The room's version was approved for `realtime.data`. */
  permitted: boolean;
  getRoom: () => Room | null;
  post: (message: VeyvoxGameBridgeHostMessage, transfer?: Transferable[]) => void;
}

interface Peer {
  identity: string;
  displayName: string;
  avatarUrl: string | null;
  /** Set while they are not reachable: when they leave the list. */
  dropAt: number | null;
}

interface EarlyMessages {
  since: number;
  packets: GameDataPacket[];
}

/** Messages and bytes per second, with `burst` seconds' worth available at once. */
class RateLimit {
  private messages: number;
  private bytes: number;
  private last = performance.now();

  constructor(private readonly burst: number) {
    this.messages = GAME_REALTIME_MAX_MESSAGES_PER_SECOND * burst;
    this.bytes = GAME_REALTIME_MAX_BYTES_PER_SECOND * burst;
  }

  take(size: number): boolean {
    const now = performance.now();
    const seconds = Math.max(0, now - this.last) / 1000;
    this.last = now;
    this.messages = Math.min(
      GAME_REALTIME_MAX_MESSAGES_PER_SECOND * this.burst,
      this.messages + seconds * GAME_REALTIME_MAX_MESSAGES_PER_SECOND,
    );
    this.bytes = Math.min(
      GAME_REALTIME_MAX_BYTES_PER_SECOND * this.burst,
      this.bytes + seconds * GAME_REALTIME_MAX_BYTES_PER_SECOND,
    );
    if (this.messages < 1 || this.bytes < size) return false;
    this.messages -= 1;
    this.bytes -= size;
    return true;
  }
}

function maxBytes(kind: GameRealtimeChannelKind): number {
  return kind === 'fast' ? GAME_REALTIME_MAX_FAST_BYTES : GAME_REALTIME_MAX_RELIABLE_BYTES;
}

function isArrayBuffer(value: unknown): value is ArrayBuffer {
  return Object.prototype.toString.call(value) === '[object ArrayBuffer]';
}

/** The packet for `data`, or null when it is neither text nor binary. */
function encode(data: unknown): Uint8Array<ArrayBuffer> | null {
  const text = typeof data === 'string';
  let bytes: Uint8Array;
  if (text) bytes = new TextEncoder().encode(data);
  else if (isArrayBuffer(data)) bytes = new Uint8Array(data);
  else if (ArrayBuffer.isView(data)) bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  else return null;
  const packet = new Uint8Array(bytes.byteLength + 1);
  packet[0] = text ? FORMAT_TEXT : FORMAT_BINARY;
  packet.set(bytes, 1);
  return packet;
}

/**
 * Messages between the browsers of the people in one game room, over the
 * LiveKit room of the call they are in.
 *
 * Voice owns the connection. This only sends on it and follows its state, over
 * a reconnect and over a new `Room` after an automatic rejoin. A peer is
 * someone in the LiveKit room whose voice status, which the server checks,
 * names this same game room; that holds for sending and for receiving.
 *
 * `fast` goes directly from browser to browser where that works
 * (`GameDirectLinks`), and through the call where it does not.
 */
export class GameRealtimeChannel {
  private readonly topic: string;
  /** How two clients find their direct way. A client that does not know it never answers. */
  private readonly linkTopic: string;
  private direct: GameDirectLinks | null = null;
  private opened = false;
  private state: ChannelState = 'closed';
  private congested = false;
  private congestedTimer: ReturnType<typeof setTimeout> | undefined;
  private statsTimer: ReturnType<typeof setTimeout> | undefined;
  private stats = NO_SAMPLE;
  private readonly shareUplink = createShareUplinkGuard();
  private room: Room | null = null;
  private readonly peers = new Map<string, Peer>();
  private announcedPeers = '';
  private readonly early = new Map<string, EarlyMessages>();
  private sendLimit = new RateLimit(1);
  private readonly receiveLimits = new Map<string, RateLimit>();
  private waitingReliableBytes = 0;
  private waitingFast = 0;
  private readonly lastErrors = new Map<GameRealtimeErrorCode, number>();
  private peerTimer: ReturnType<typeof setTimeout> | undefined;
  private refreshQueued = false;
  private unsubscribe: (() => void)[] = [];

  constructor(private readonly options: GameRealtimeChannelOptions) {
    this.topic = gameTopic(options.gameId, options.roomId);
    this.linkTopic = `${this.topic}:link`;
  }

  open(requestId: string): void {
    const answer = (code?: GameRealtimeErrorCode) => this.options.post({
      type: 'host:realtime_opened',
      requestId,
      ok: code === undefined,
      selfId: this.options.selfId,
      maxFastBytes: GAME_REALTIME_MAX_FAST_BYTES,
      maxReliableBytes: GAME_REALTIME_MAX_RELIABLE_BYTES,
      ...(code ? { code } : {}),
    });
    if (!this.options.permitted) return answer('not_permitted');
    const state = this.currentState();
    if (state === 'closed') return answer('closed');

    answer();
    if (!this.opened) {
      this.opened = true;
      this.direct = this.createDirect();
      this.unsubscribe = [
        onGameData(this.receive),
        useVoiceStore.subscribe((now, before) => {
          if (now.voiceUserStates !== before.voiceUserStates
            || now.participants !== before.participants
            || now.isLiveKitConnected !== before.isLiveKitConnected
            || now.voiceConnectionStatus !== before.voiceConnectionStatus
            || now.voiceRejoinPending !== before.voiceRejoinPending
            || now.currentVoiceChannelId !== before.currentVoiceChannelId) this.queueRefresh();
        }),
      ];
    }
    // Asked again, the game gets the whole picture again.
    this.state = state;
    this.announcedPeers = '';
    this.postState();
    this.refresh();
    this.watchStats();
  }

  /** Ends the channel. The game can open it again. */
  close(): void {
    if (!this.opened) return;
    this.opened = false;
    for (const stop of this.unsubscribe) stop();
    this.unsubscribe = [];
    this.direct?.close();
    this.direct = null;
    this.shareUplink.stop(this.room);
    this.followRoom(null);
    clearTimeout(this.peerTimer);
    clearTimeout(this.statsTimer);
    this.statsTimer = undefined;
    this.stats = NO_SAMPLE;
    this.peers.clear();
    this.early.clear();
    this.receiveLimits.clear();
    this.state = 'closed';
    this.postState();
  }

  send(message: SendMessage): void {
    if (!Array.isArray(message.to) || (message.channel !== 'fast' && message.channel !== 'reliable')) return;
    if (!this.options.permitted) return this.fail('not_permitted');
    if (!this.opened || this.state === 'closed') return this.fail('closed');
    const reliable = message.channel === 'reliable';
    const packet = encode(message.data);
    if (!packet) return;
    const size = packet.byteLength - 1;
    if (size > maxBytes(message.channel)) return this.fail('too_large');
    const room = this.room;
    if (this.state !== 'open' || !room) {
      // A stale snapshot is worth nothing. A lost reliable message is, so the
      // game hears about it and decides what to send once the call is back.
      if (reliable) this.fail('closed');
      return;
    }

    const identities: string[] = [];
    const direct: string[] = [];
    let stranger = false;
    for (const userId of new Set(message.to.slice(0, MAX_RECIPIENTS))) {
      const peer = this.peers.get(userId);
      if (!peer) stranger = true;
      else if (peer.dropAt !== null) continue;
      else if (!reliable && this.direct?.isOpen(userId)) direct.push(userId);
      else identities.push(peer.identity);
    }
    if (stranger) this.fail('not_peer');
    if (identities.length + direct.length === 0) return;
    if (reliable && this.waitingReliableBytes + size > MAX_WAITING_RELIABLE_BYTES) return this.fail('rate_limited');
    if (direct.length === 0 && !reliable && this.waitingFast >= MAX_WAITING_FAST) return;
    if (!this.sendLimit.take(size)) return this.fail('rate_limited');
    const { sentAt } = message as { sentAt?: unknown };
    if (typeof sentAt === 'number') recordSample('gameToPublish', sharedNow() - sentAt);

    for (const userId of direct) this.direct?.send(userId, packet);
    // An empty list would mean everyone in the call.
    if (identities.length === 0 || (!reliable && this.waitingFast >= MAX_WAITING_FAST)) return;

    if (reliable) this.waitingReliableBytes += size;
    else this.waitingFast += 1;
    void room.localParticipant
      .publishData(packet, { reliable, topic: this.topic, destinationIdentities: identities })
      .catch(() => {
        // The connection went away under it; the state change says so.
        if (reliable) this.fail('closed');
      })
      .finally(() => {
        if (reliable) this.waitingReliableBytes -= size;
        else this.waitingFast -= 1;
      });
  }

  private createDirect(): GameDirectLinks | null {
    if (typeof RTCPeerConnection === 'undefined') return null;
    return new GameDirectLinks({
      selfId: this.options.selfId,
      iceServers: () => (this.room ? getIceServers(this.room) : []),
      signal: (userId, signal) => this.sendSignal(userId, signal),
      onPacket: (userId, payload) => {
        const peer = this.peers.get(userId);
        if (!peer) return;
        this.receive({
          topic: this.topic, identity: peer.identity, payload, reliable: false,
          ...(gamePerfEnabled && { receivedAt: sharedNow() }),
        });
      },
      onChange: () => this.announcePeers(),
    });
  }

  private sendSignal(userId: string, signal: DirectSignal): void {
    const peer = this.peers.get(userId);
    if (!peer || this.state !== 'open') return;
    this.room?.localParticipant
      .publishData(new TextEncoder().encode(JSON.stringify(signal)), {
        reliable: true, topic: this.linkTopic, destinationIdentities: [peer.identity],
      })
      // The connection went away under it; the links try again.
      .catch(() => {});
  }

  private receiveSignal(packet: GameDataPacket): void {
    const { userId } = parseIdentity(packet.identity);
    if (!packet.reliable || packet.payload.byteLength > MAX_SIGNAL_BYTES || this.peers.get(userId)?.identity !== packet.identity) return;
    let data: unknown;
    try { data = JSON.parse(new TextDecoder().decode(packet.payload)); } catch { return; }
    const signal = readDirectSignal(data);
    if (signal) this.direct?.receive(userId, signal);
  }

  private readonly receive = (packet: GameDataPacket): void => {
    if (packet.topic === this.linkTopic) return this.receiveSignal(packet);
    if (packet.topic !== this.topic) return;
    const size = packet.payload.byteLength - 1;
    if (size < 0 || size > maxBytes(packet.reliable ? 'reliable' : 'fast')) return;
    let limit = this.receiveLimits.get(packet.identity);
    if (!limit) {
      // Twice the sender's burst: the network bunches up what was sent evenly.
      limit = new RateLimit(2);
      this.receiveLimits.set(packet.identity, limit);
    }
    if (!limit.take(size)) return;

    const { userId } = parseIdentity(packet.identity);
    if (this.peers.get(userId)?.identity === packet.identity) this.deliver(userId, packet);
    else if (packet.reliable) this.holdEarly(packet);
  };

  private deliver(from: string, packet: GameDataPacket): void {
    const body = packet.payload.slice(1);
    const measured = packet.receivedAt === undefined ? undefined : { receivedAt: packet.receivedAt };
    const channel = packet.reliable ? 'reliable' as const : 'fast' as const;
    if (packet.payload[0] === FORMAT_TEXT) {
      this.options.post({ type: 'host:realtime_message', from, channel, data: new TextDecoder().decode(body), ...measured });
    } else if (packet.payload[0] === FORMAT_BINARY) {
      const data = body.buffer as ArrayBuffer;
      this.options.post({ type: 'host:realtime_message', from, channel, data, ...measured }, [data]);
    }
  }

  private holdEarly(packet: GameDataPacket): void {
    const now = performance.now();
    const held = this.early.get(packet.identity);
    if (!held || now - held.since > EARLY_MESSAGE_MS) {
      this.early.set(packet.identity, { since: now, packets: [packet] });
    } else if (held.packets.length < EARLY_MESSAGES_PER_SENDER) {
      held.packets.push(packet);
    }
  }

  private currentState(): ChannelState {
    const voice = useVoiceStore.getState();
    if (voice.currentVoiceChannelId !== this.options.channelId) return 'closed';
    if (voice.isLiveKitConnected && voice.voiceConnectionStatus === 'connected'
      && this.options.getRoom()?.state === ConnectionState.Connected) return 'open';
    return isVoiceRecovering(voice) || voice.isLiveKitConnected ? 'reconnecting' : 'closed';
  }

  /** After the update that asked for it: a drop and its rejoin arrive as two. */
  private readonly queueRefresh = (): void => {
    if (this.refreshQueued) return;
    this.refreshQueued = true;
    queueMicrotask(() => {
      this.refreshQueued = false;
      this.refresh();
    });
  };

  private refresh(): void {
    if (!this.opened) return;
    this.followRoom(this.options.getRoom());
    const state = this.currentState();
    if (state !== this.state) {
      this.state = state;
      if (state === 'open') {
        this.setCongested(false, false);
        // Nobody could be seen coming back meanwhile: their time starts now.
        for (const peer of this.peers.values()) peer.dropAt = null;
      }
      this.postState();
    }
    if (state === 'open') this.syncPeers();
    else clearTimeout(this.peerTimer);
  }

  private followRoom(room: Room | null): void {
    if (this.room === room) return;
    this.room
      ?.off(RoomEvent.ParticipantConnected, this.queueRefresh)
      .off(RoomEvent.ParticipantDisconnected, this.queueRefresh)
      .off(RoomEvent.DCBufferStatusChanged, this.bufferChanged);
    this.room = room;
    this.setCongested(false, false);
    room
      ?.on(RoomEvent.ParticipantConnected, this.queueRefresh)
      .on(RoomEvent.ParticipantDisconnected, this.queueRefresh)
      .on(RoomEvent.DCBufferStatusChanged, this.bufferChanged);
  }

  private readonly bufferChanged = (isLow: boolean, kind: unknown): void => {
    if (kind !== DataPacket_Kind.LOSSY) return;
    if (isLow) {
      this.setCongested(false, true);
      return;
    }
    countWork('fullQueue');
    this.congestedTimer ??= setTimeout(() => this.setCongested(true, true), CONGESTED_AFTER_MS);
  };

  private setCongested(congested: boolean, tell: boolean): void {
    clearTimeout(this.congestedTimer);
    this.congestedTimer = undefined;
    if (this.congested === congested) return;
    this.congested = congested;
    if (congested) countWork('congestion');
    if (tell) this.postState();
  }

  private watchStats(): void {
    clearTimeout(this.statsTimer);
    const sample = createConnectionSampler();
    const read = async () => {
      const room = this.state === 'open' ? this.room : null;
      const next = room ? await sample(room) : this.stats;
      // Closed, or opened again with a watch of its own, while the browser answered.
      if (this.statsTimer !== timer) return;
      const changed = next.rttMs !== this.stats.rttMs || next.lossPercent !== this.stats.lossPercent;
      this.stats = next;
      if (changed) this.postState();
      if (room) this.shareUplink.update(room, next);
      timer = this.statsTimer = setTimeout(() => { void read(); }, STATS_INTERVAL_MS);
    };
    let timer = this.statsTimer = setTimeout(() => { void read(); }, 0);
  }

  private isInGameRoom(userId: string): boolean {
    const game = useVoiceStore.getState().voiceUserStates.get(userId)?.game;
    return game?.gameId === this.options.gameId && game.roomId === this.options.roomId;
  }

  private syncPeers(): void {
    const room = this.room;
    if (!room) return;
    const now = performance.now();
    const { participants, voiceUserStates } = useVoiceStore.getState();
    const reachable = new Set<string>();

    for (const { identity } of room.remoteParticipants.values()) {
      const { userId, username } = parseIdentity(identity);
      if (userId === this.options.selfId || !this.isInGameRoom(userId)) continue;
      reachable.add(userId);
      const user = participants.find((participant) => participant.identity === identity)?.cachedUser;
      const known = this.peers.get(userId);
      this.peers.set(userId, {
        identity,
        displayName: user ? userDisplayName(user) : known?.displayName ?? username,
        avatarUrl: user ? user.avatar ?? null : known?.avatarUrl ?? null,
        dropAt: null,
      });
    }

    let next = Infinity;
    for (const [userId, peer] of this.peers) {
      if (reachable.has(userId)) continue;
      // A dropped connection clears the status; one that names no game, or
      // another one, is the person having closed this one.
      const left = voiceUserStates.has(userId) && !this.isInGameRoom(userId);
      peer.dropAt = Math.min(peer.dropAt ?? Infinity, now + (left ? LEFT_PEER_MS : DROPPED_PEER_MS));
      if (peer.dropAt <= now) this.peers.delete(userId);
      else next = Math.min(next, peer.dropAt);
    }
    clearTimeout(this.peerTimer);
    if (next !== Infinity) this.peerTimer = setTimeout(this.queueRefresh, next - now + 1);

    this.direct?.sync(reachable);
    this.announcePeers();
    this.deliverEarly(now);
  }

  private announcePeers(): void {
    const peers: GameRealtimePeer[] = [...this.peers].map(([userId, peer]) => ({
      userId,
      displayName: peer.displayName,
      avatarUrl: peer.avatarUrl,
      connected: peer.dropAt === null,
      ...(this.direct?.isOpen(userId) && { direct: true }),
    }));
    const list = JSON.stringify(peers);
    if (list === this.announcedPeers) return;
    this.announcedPeers = list;
    this.options.post({ type: 'host:realtime_peers', peers });
  }

  private deliverEarly(now: number): void {
    for (const [identity, { since, packets }] of this.early) {
      const { userId } = parseIdentity(identity);
      const isPeer = this.peers.get(userId)?.identity === identity;
      if (!isPeer && now - since <= EARLY_MESSAGE_MS) continue;
      this.early.delete(identity);
      if (isPeer && now - since <= EARLY_MESSAGE_MS) for (const packet of packets) this.deliver(userId, packet);
    }
  }

  private postState(): void {
    this.options.post({
      type: 'host:realtime_state',
      state: this.state,
      congested: this.state === 'open' && this.congested,
      ...(this.stats.rttMs === null ? {} : { rttMs: this.stats.rttMs }),
      ...(this.stats.lossPercent === null ? {} : { lossPercent: this.stats.lossPercent }),
    });
  }

  private fail(code: GameRealtimeErrorCode): void {
    const now = performance.now();
    const last = this.lastErrors.get(code);
    if (last !== undefined && now - last < ERROR_INTERVAL_MS) return;
    this.lastErrors.set(code, now);
    this.options.post({ type: 'host:realtime_error', code });
  }
}
