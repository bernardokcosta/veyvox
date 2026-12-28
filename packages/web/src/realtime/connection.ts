import type { ClientEvent, ServerEvent } from '@veyvox/shared/src/protocol';
import { recordDiagnostic } from '../utils/diagnostics';

/**
 * The one connection to the server, without React and without stores.
 *
 * The server keeps a session for a while after its connection breaks. The
 * client counts what it gets in it, and a new connection says how far it came:
 * then only what was missed follows, and nothing has to be loaded again.
 * See docs/systems/websocket.md, "Sessions".
 */

// A socket whose network is gone (Wi-Fi to mobile data, a laptop that slept)
// stays OPEN for minutes, so silence is what tells. The heartbeat gets a pong
// every 15 s; three ticks without any traffic mean the socket is dead.
const HEARTBEAT_MS = 15_000;
const SILENT_TICKS_LIMIT = 3;
// Ticks a stalled page receives all at once are one tick: the traffic that
// arrived meanwhile is queued behind them.
const TICK_BURST_MS = 5_000;
// After a network change, or when the page comes back with no recent traffic,
// one ping settles it sooner.
const PROBE_TIMEOUT_MS = 5_000;
const RECENT_TRAFFIC_MS = 20_000;
const FIRST_RETRY_MS = 1_000;
const LAST_RETRY_MS = 30_000;

/** What the server does not count, because it is about the connection and not in the session. */
const UNCOUNTED: ReadonlySet<ServerEvent['type']> = new Set(['ready', 'resumed', 'pong']);

export interface ConnectionOptions {
  /** Of the server, `https://example.com`. */
  origin: string;
  token: string;
  /** Whether this connection is still the one of the signed-in account. */
  isOwned: () => boolean;
  /**
   * An event, except `pong`. `isCurrent` stays true for as long as the session
   * goes on, over reconnects: afterwards a `ready` has replaced everything.
   */
  onEvent: (event: ServerEvent, isCurrent: () => boolean) => void;
  /** The server did not let the token in. The connection keeps trying. */
  onRefused: () => void;
}

/** Half of the time or up to all of it, so that everybody does not come back at once after a restart. */
function retryDelay(attempt: number): number {
  const longest = Math.min(FIRST_RETRY_MS * 2 ** attempt, LAST_RETRY_MS);
  return longest / 2 + Math.random() * (longest / 2);
}

/** A worker, because a page in the background gets its own timers late. */
function createHeartbeat(onTick: () => void): () => void {
  const url = URL.createObjectURL(new Blob(
    [`setInterval(function() { self.postMessage('tick'); }, ${HEARTBEAT_MS});`],
    { type: 'application/javascript' },
  ));
  const worker = new Worker(url);
  worker.onmessage = onTick;
  return () => {
    worker.terminate();
    URL.revokeObjectURL(url);
  };
}

export class Connection {
  private ws: WebSocket | null = null;
  private stopped = false;
  private stopHeartbeat: (() => void) | null = null;
  private stopWatching: (() => void) | null = null;

  /** What resumes the session. Null until the server gave one. */
  private session: string | null = null;
  /** How many events of the session arrived. */
  private seen = 0;
  /** Whether the socket has been let into a session. */
  private live = false;
  /** Changes with the session, so that late answers know they are too late. */
  private generation = 0;

  private attempts = 0;
  private retryTimer: ReturnType<typeof setTimeout> | undefined;
  private connectingSince = 0;

  private lastInboundAt = 0;
  private lastTickAt = 0;
  private silentTicks = 0;
  private probeUnanswered = false;
  private probeTimer: ReturnType<typeof setTimeout> | undefined;

  // The server answers pings that come together with one pong. So there is only
  // one on its way at a time, and it is clear which one a pong belongs to.
  private pingOnItsWay = false;
  private behindThisPing: Array<() => void> = [];
  private behindTheNextPing: Array<() => void> = [];

  constructor(private readonly options: ConnectionOptions) {}

  get isOpen(): boolean {
    return this.isMine() && this.ws?.readyState === WebSocket.OPEN;
  }

  start(): void {
    this.stopWatching = this.watchNetwork();
    this.connect();
  }

  stop(): void {
    this.stopped = true;
    this.generation++;
    this.stopWatching?.();
    this.stopWatching = null;
    clearTimeout(this.retryTimer);
    this.dropSocket();
  }

  /** False means not handed to an open socket: callers must not count it as sent. */
  send(event: Exclude<ClientEvent, { type: 'auth' | 'resume' | 'ping' }>): boolean {
    if (!this.isOpen) {
      return false;
    }

    this.write(event);
    return true;
  }

  /**
   * Calls back once the server has handled everything sent so far and what it
   * answered has arrived, or once the socket is gone and nobody will ever know.
   */
  fence(done: () => void): void {
    if (!this.isOpen) {
      done();
      return;
    }

    this.behindTheNextPing.push(done);
    this.ping();
  }

  private isMine(): boolean {
    return !this.stopped && this.options.isOwned();
  }

  private write(event: ClientEvent): void {
    this.ws?.send(JSON.stringify(event));
  }

  private connect(): void {
    if (!this.isMine()) {
      return;
    }

    clearTimeout(this.retryTimer);
    this.retryTimer = undefined;
    const url = new URL('/ws', this.options.origin);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    const ws = new WebSocket(url.toString());
    this.ws = ws;
    this.live = false;
    this.connectingSince = Date.now();
    const isCurrent = () => this.isMine() && this.ws === ws;

    ws.onopen = () => {
      if (!isCurrent()) {
        ws.close();
        return;
      }

      const { token } = this.options;
      this.write(this.session === null
        ? { type: 'auth', token, resumable: true }
        : { type: 'resume', token, session: this.session, seen: this.seen });
      this.lastInboundAt = this.lastTickAt = Date.now();
      this.silentTicks = 0;
      this.stopHeartbeat = createHeartbeat(() => {
        if (isCurrent() && ws.readyState === WebSocket.OPEN) {
          this.beat();
        }
      });
    };

    ws.onmessage = message => {
      if (isCurrent()) {
        this.receive(message.data as string);
      }
    };

    ws.onclose = event => {
      if (!isCurrent()) {
        return;
      }

      recordDiagnostic({ event: 'ws-closed', subsystem: 'websocket', level: event.code === 1000 ? 'info' : 'warning', reason: event.code });
      this.dropSocket();
      this.retryTimer = setTimeout(() => this.connect(), retryDelay(this.attempts));
      this.attempts++;
      recordDiagnostic({ event: 'ws-reconnect', subsystem: 'websocket', level: 'warning', attempt: this.attempts });
    };

    ws.onerror = () => {
      if (isCurrent()) {
        ws.close();
      }
    };
  }

  private receive(data: string): void {
    this.lastInboundAt = Date.now();
    this.silentTicks = 0;
    this.probeUnanswered = false;

    let event: ServerEvent | null = null;
    try {
      event = JSON.parse(data) as ServerEvent | null;
    } catch {
      console.error('Failed to parse WebSocket message');
    }
    // Counted whatever comes of it: the server counts what it sent.
    if (this.live && !(event && UNCOUNTED.has(event.type))) {
      this.seen++;
    }
    if (!event || typeof event !== 'object' || typeof event.type !== 'string') {
      return;
    }

    switch (event.type) {
      case 'pong':
        this.receivePong();
        return;
      case 'ready':
        this.enter();
        this.session = event.session ?? null;
        this.seen = 0;
        this.generation++;
        break;
      case 'resumed':
        this.enter();
        break;
      case 'error':
        if (!this.live) {
          this.options.onRefused();
        }
        break;
      default:
    }

    const { generation } = this;
    const isCurrent = () => this.isMine() && this.generation === generation;
    try {
      this.options.onEvent(event, isCurrent);
    } catch (error) {
      console.error('Error handling WS event "%s":', event.type, error);
    }
  }

  private enter(): void {
    this.live = true;
    this.attempts = 0;
  }

  /** Forgets the socket and what belonged to it. The session stays, to be resumed. */
  private dropSocket(): void {
    const old = this.ws;
    this.ws = null;
    this.live = false;
    this.stopHeartbeat?.();
    this.stopHeartbeat = null;
    clearTimeout(this.probeTimer);
    this.probeTimer = undefined;

    const waiting = [...this.behindThisPing, ...this.behindTheNextPing];
    this.pingOnItsWay = false;
    this.behindThisPing = [];
    this.behindTheNextPing = [];
    for (const done of waiting) {
      done();
    }
    old?.close();
  }

  /**
   * Drops the socket and connects again now. Its `onclose` is not waited for:
   * on a dead network the closing handshake takes as long as the timeout this
   * avoids.
   */
  private replaceSocket(): void {
    if (this.ws) {
      recordDiagnostic({ event: 'ws-reconnect', subsystem: 'websocket', level: 'warning', state: 'unresponsive' });
    }
    this.dropSocket();
    this.attempts = 0;
    this.connect();
  }

  private ping(): void {
    if (this.pingOnItsWay) {
      return;
    }

    this.pingOnItsWay = true;
    this.behindThisPing = this.behindTheNextPing;
    this.behindTheNextPing = [];
    // Saying how far it came lets the server forget what it kept until there.
    this.write(this.live && this.session !== null ? { type: 'ping', seen: this.seen } : { type: 'ping' });
  }

  private receivePong(): void {
    const answered = this.behindThisPing;
    this.pingOnItsWay = false;
    this.behindThisPing = [];
    if (this.behindTheNextPing.length > 0) {
      this.ping();
    }
    for (const done of answered) {
      done();
    }
  }

  private beat(): void {
    const now = Date.now();
    if (now - this.lastTickAt >= TICK_BURST_MS) {
      this.silentTicks++;
    }
    this.lastTickAt = now;
    if (this.silentTicks >= SILENT_TICKS_LIMIT) {
      this.replaceSocket();
      return;
    }
    this.ping();
  }

  /** One ping; no traffic at all by the timeout means the socket is dead. */
  private probe(): void {
    if (this.probeTimer !== undefined) {
      return;
    }

    const { ws } = this;
    const since = Date.now();
    this.probeUnanswered = true;
    this.ping();
    this.probeTimer = setTimeout(() => {
      this.probeTimer = undefined;
      if (!this.isMine() || this.ws !== ws || !this.probeUnanswered) {
        return;
      }
      // The page was suspended meanwhile and the answer may be queued: ask again.
      if (Date.now() - since > PROBE_TIMEOUT_MS * 2) {
        this.probe();
        return;
      }
      this.replaceSocket();
    }, PROBE_TIMEOUT_MS);
  }

  /**
   * The network changed, or the page came back to the screen: connect now
   * instead of at the end of the wait, and find out whether an open socket
   * still answers.
   */
  private check(networkChanged: boolean): void {
    if (!this.isMine()) {
      return;
    }

    if (this.ws?.readyState === WebSocket.OPEN) {
      if (networkChanged || Date.now() - this.lastInboundAt >= RECENT_TRAFFIC_MS) {
        this.probe();
      }
      return;
    }

    const attemptIsFresh = Date.now() - this.connectingSince < PROBE_TIMEOUT_MS;
    if (this.ws?.readyState === WebSocket.CONNECTING && !networkChanged && attemptIsFresh) {
      return;
    }
    this.replaceSocket();
  }

  /** Watches for both. Returns the cleanup. */
  private watchNetwork(): () => void {
    const onOnline = () => this.check(true);
    const onVisible = () => {
      if (document.visibilityState === 'visible') {
        this.check(false);
      }
    };

    // Android moves from Wi-Fi to mobile data without going offline in between.
    // `change` also fires for speed estimates, so only a new kind of network counts.
    const network = (navigator as Navigator & { connection?: EventTarget & { type?: string } }).connection;
    let networkType = network?.type;
    const onNetworkChange = () => {
      if (network?.type === networkType) {
        return;
      }
      networkType = network?.type;
      if (networkType !== 'none') {
        this.check(true);
      }
    };

    window.addEventListener('online', onOnline);
    document.addEventListener('visibilitychange', onVisible);
    network?.addEventListener('change', onNetworkChange);
    return () => {
      window.removeEventListener('online', onOnline);
      document.removeEventListener('visibilitychange', onVisible);
      network?.removeEventListener('change', onNetworkChange);
    };
  }
}
