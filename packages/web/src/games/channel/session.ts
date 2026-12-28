import type {
  GameRealtimeErrorCode,
  GameRealtimePeer,
  VeyvoxGameBridgeClientMessage,
  VeyvoxGameBridgeHostMessage,
} from '@veyvox/shared/src/games';
import { PING_MS, QualityMeter } from './quality';
import { RateLimit } from './rateLimit';
import type { Admission, Transport, TransportEvents } from './transport';
import {
  bytesOf,
  EVERYBODY,
  GAME,
  MAX_RELIABLE_BYTES,
  MOST_FAST_BYTES,
  readMessage,
  writeData,
  writePing,
  writeSignal,
  type Data,
  type Roster,
  type Way,
} from './wire';

/** Without an answer over UDP for this long, the network lets none through. */
const DIRECT_PATIENCE_MS = 2_500;
const RELAY_PATIENCE_MS = 8_000;
/** Waits between attempts. The last one repeats. */
const RETRY_MS = [0, 250, 1_000, 2_000];
const CONGESTED_AFTER_MS = 50;
const CONGESTION_CHECK_MS = 25;
const STATE_MS = 1_000;
const ERROR_INTERVAL_MS = 1_000;

type SendMessage = Extract<VeyvoxGameBridgeClientMessage, { type: 'game:realtime_send' }>;
export type People = Record<string, { displayName: string; avatarUrl: string | null }>;

/** Why there is no admission. `later` is worth another try. */
export type NoAdmission = 'closed' | 'not_permitted' | 'later';

export interface SessionOptions {
  /** To the game. */
  post: (message: VeyvoxGameBridgeHostMessage, transfer?: Transferable[]) => void;
  /** Asks the server to let us in. */
  admit: () => Promise<Admission | NoAdmission>;
  /** How another player wants to connect directly. */
  onSignal: (from: string, signal: unknown) => void;
  /** `null` where the browser has no WebTransport. */
  connectDirectly: ((admission: Admission, events: TransportEvents, patienceMs: number) => Promise<Transport>) | null;
  connectThroughServer: (admission: Admission, events: TransportEvents, patienceMs: number) => Promise<Transport>;
  now?: () => number;
}

/**
 * The connection of one game to the other players and to its rules on the server. It
 * runs in a worker, so that neither drawing Veyvox nor drawing the game holds it up.
 */
export class ChannelSession {
  private state: 'open' | 'reconnecting' | 'closed' = 'reconnecting';
  private transport: Transport | null = null;
  private roster: Roster | null = null;
  private people: People = {};
  private readonly seats = new Map<string, number>();
  private readonly players = new Map<number, string>();
  private readonly quality = new QualityMeter();
  private readonly limit: RateLimit;
  private readonly lastErrors = new Map<GameRealtimeErrorCode, number>();
  private readonly timers: ReturnType<typeof setInterval>[] = [];
  private usesRelay: boolean;
  private behindSince: number | null = null;
  private isCongested = false;
  private lastState = '';
  private readonly now: () => number;

  constructor(private readonly options: SessionOptions) {
    this.now = options.now ?? (() => performance.now());
    this.usesRelay = options.connectDirectly === null;
    this.limit = new RateLimit(this.now());
    this.timers.push(
      setInterval(() => this.ping(), PING_MS),
      setInterval(() => this.watchCongestion(), CONGESTION_CHECK_MS),
      setInterval(() => this.postState(), STATE_MS),
    );
    this.postState();
    void this.keepConnected();
  }

  /** The game asked again, so it gets the whole picture again. */
  repeat(): void {
    this.lastState = '';
    this.postState();
    this.postPeers();
  }

  setPeople(people: People): void {
    this.people = people;
    this.postPeers();
  }

  signal(to: string, signal: unknown): void {
    const seat = this.seats.get(to);
    if (seat !== undefined) {
      this.transport?.send(writeSignal(seat, signal), 'reliable');
    }
  }

  close(): void {
    this.finish();
  }

  send(message: SendMessage): void {
    const { channel, to } = message;
    if (channel !== 'fast' && channel !== 'reliable') {
      return;
    }
    const content = bytesOf(message.data);
    if (!content) {
      return;
    }

    const size = content.bytes.byteLength;
    if (size > (channel === 'fast' ? MOST_FAST_BYTES : MAX_RELIABLE_BYTES)) {
      this.fail('too_large');
      return;
    }
    if (this.state !== 'open') {
      // An old position is worth nothing. A lost reliable message is, so the game
      // hears of it and decides what to say once it is back.
      if (channel === 'reliable' || this.state === 'closed') {
        this.fail('closed');
      }
      return;
    }

    for (const seat of this.seatsOf(to)) {
      if (!this.limit.take(size, this.now())) {
        this.fail('rate_limited');
        return;
      }
      this.transport?.send(writeData(seat, content.isText, content.bytes), channel);
    }
  }

  /** The seats a message goes to; one that stands for all where it can. */
  private seatsOf(to: unknown): number[] {
    if (to === 'all') {
      return [EVERYBODY];
    }
    if (to === 'game') {
      if (this.roster?.ticksPerSecond === undefined) {
        this.fail('not_peer');
        return [];
      }
      return [GAME];
    }
    if (!Array.isArray(to)) {
      return [];
    }

    const wanted = new Set<number>();
    for (const userId of new Set(to as unknown[])) {
      const seat = typeof userId === 'string' ? this.seats.get(userId) : undefined;
      if (seat === undefined || seat === this.roster?.seat) {
        this.fail('not_peer');
      } else {
        wanted.add(seat);
      }
    }
    const others = this.seats.size - 1;
    return others > 1 && wanted.size === others ? [EVERYBODY] : [...wanted];
  }

  private async keepConnected(): Promise<void> {
    let failures = 0;
    while (this.state !== 'closed') {
      await this.wait(RETRY_MS[Math.min(failures, RETRY_MS.length - 1)]!);
      failures += 1;
      const admission = await this.options.admit().catch((): NoAdmission => 'later');
      if (this.isClosed()) {
        return;
      }
      if (admission === 'closed' || admission === 'not_permitted') {
        this.fail(admission);
        this.finish();
        return;
      }
      if (admission === 'later') {
        continue;
      }

      const wasOpen = await this.stayConnected(admission);
      if (wasOpen) {
        failures = 0;
      }
    }
  }

  /** Until the connection ends. Says whether there was one. */
  private async stayConnected(admission: Admission): Promise<boolean> {
    // Who is there is new with every connection.
    this.roster = null;
    let ended: () => void = () => {};
    const end = new Promise<void>((resolve) => { ended = resolve; });
    const events: TransportEvents = { onMessage: (message, way) => this.receive(message, way), onEnd: () => { this.lose(); ended(); } };

    const direct = this.usesRelay ? null : this.options.connectDirectly;
    let transport: Transport;
    try {
      transport = direct
        ? await direct(admission, events, DIRECT_PATIENCE_MS)
        : await this.options.connectThroughServer(admission, events, RELAY_PATIENCE_MS);
    } catch {
      // The next attempt goes the other way. Once a way works, it stays the first.
      this.usesRelay = this.options.connectDirectly === null || !this.usesRelay;
      return false;
    }
    if (this.isClosed()) {
      transport.close();
      return false;
    }

    this.transport = transport;
    this.settle();
    await end;
    return true;
  }

  private lose(): void {
    this.transport = null;
    if (this.isClosed()) {
      return;
    }
    this.state = 'reconnecting';
    this.isCongested = false;
    this.quality.forget();
    this.postState();
  }

  private receive(bytes: Uint8Array, way: Way): void {
    const message = readMessage(bytes);
    if (!message || this.isClosed()) {
      return;
    }

    switch (message.type) {
      case 'data':
        this.deliver(message.from, message.data, way);
        break;
      case 'pong':
        this.quality.answered(message.sentAt, this.now());
        break;
      case 'signal': {
        const from = this.players.get(message.from);
        if (from !== undefined) {
          this.options.onSignal(from, message.signal);
        }
        break;
      }
      case 'roster':
        this.setRoster(message.roster);
        break;
    }
  }

  private deliver(seat: number, data: Data, channel: Way): void {
    const from = seat === GAME ? 'game' : this.players.get(seat);
    if (from === undefined) {
      return;
    }
    this.options.post(
      { type: 'host:realtime_message', from, channel, data },
      typeof data === 'string' ? [] : [data],
    );
  }

  private setRoster(roster: Roster): void {
    this.roster = roster;
    this.seats.clear();
    this.players.clear();
    for (const { seat, userId } of roster.players) {
      this.seats.set(userId, seat);
      this.players.set(seat, userId);
    }
    this.settle();
    this.postPeers();
  }

  /** Open is it once there is a connection and we know who else is there. */
  private settle(): void {
    if (this.state === 'reconnecting' && this.transport && this.roster) {
      this.state = 'open';
      this.postState();
    }
  }

  private postPeers(): void {
    if (!this.roster) {
      return;
    }
    const { seat: own, ticksPerSecond } = this.roster;
    const peers: GameRealtimePeer[] = this.roster.players
      .filter(({ seat }) => seat !== own)
      .map(({ seat, userId, connected }) => ({
        userId,
        displayName: this.people[userId]?.displayName ?? '',
        avatarUrl: this.people[userId]?.avatarUrl ?? null,
        connected,
        seat,
      }));
    this.options.post({
      type: 'host:realtime_peers',
      peers,
      seat: own,
      ...(ticksPerSecond === undefined ? {} : { ticksPerSecond }),
    });
  }

  private postState(): void {
    const message: VeyvoxGameBridgeHostMessage = {
      type: 'host:realtime_state',
      state: this.state,
      congested: this.state === 'open' && this.isCongested,
      ...(this.state === 'open' ? this.quality.read(this.now()) : {}),
    };
    const text = JSON.stringify(message);
    if (text !== this.lastState) {
      this.lastState = text;
      this.options.post(message);
    }
  }

  private ping(): void {
    if (this.state === 'open') {
      const now = this.now();
      this.quality.sent(now);
      this.transport?.send(writePing(now), 'fast');
    }
  }

  private watchCongestion(): void {
    const isBehind = this.transport?.isBehind() ?? false;
    if (!isBehind) {
      this.behindSince = null;
    } else {
      this.behindSince ??= this.now();
    }
    const isCongested = this.behindSince !== null && this.now() - this.behindSince >= CONGESTED_AFTER_MS;
    if (isCongested !== this.isCongested) {
      this.isCongested = isCongested;
      this.postState();
    }
  }

  private fail(code: GameRealtimeErrorCode): void {
    const now = this.now();
    const last = this.lastErrors.get(code);
    if (last === undefined || now - last >= ERROR_INTERVAL_MS) {
      this.lastErrors.set(code, now);
      this.options.post({ type: 'host:realtime_error', code });
    }
  }

  private finish(): void {
    if (this.isClosed()) {
      return;
    }
    this.state = 'closed';
    this.timers.forEach(clearInterval);
    this.transport?.close();
    this.transport = null;
    this.postState();
  }

  /** A method, because it changes while others wait. */
  private isClosed(): boolean {
    return this.state === 'closed';
  }

  private wait(ms: number): Promise<void> {
    return ms === 0 ? Promise.resolve() : new Promise((resolve) => { setTimeout(resolve, ms); });
  }
}
