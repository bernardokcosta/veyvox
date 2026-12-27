/** What two clients tell each other, over the call, to connect directly. */
export type DirectSignal =
  /** "I know how." `heard` is the session of the other side, once theirs has arrived. */
  | { type: 'ready'; session: string; heard: string | null }
  | { type: 'offer' | 'answer'; attempt: string; sdp: string }
  | { type: 'candidate'; attempt: string; candidate: RTCIceCandidateInit };

export interface GameDirectLinksOptions {
  selfId: string;
  iceServers: () => RTCIceServer[];
  /** Reliable and in order, to one peer. */
  signal: (userId: string, signal: DirectSignal) => void;
  onPacket: (userId: string, packet: Uint8Array) => void;
  /** Someone became reachable directly, or stopped being. */
  onChange: () => void;
}

const PING_MS = 250;
/** Silence after which packets go through the call again, until something is heard. */
const SILENT_MS = 1_500;
/** How long an attempt may take, and a link stay silent, before a new one. */
const ATTEMPT_MS = 10_000;
/** Between two attempts, whoever asks: a connection costs memory and a port. */
const MIN_GAP_MS = 1_000;
const FIRST_RETRY_MS = 5_000;
const MAX_RETRY_MS = 60_000;
/** A packet that finds this much waiting is dropped: a newer one follows. */
const MAX_WAITING_BYTES = 1_200;
const MAX_SDP_LENGTH = 12_000;
const MAX_CANDIDATE_LENGTH = 1_000;
/** First byte of a ping; those of the game's packets are 0 and 1. The second byte says whether we hear them. */
const FORMAT_PING = 2;

interface Link {
  /** The peer's `GameDirectLinks`, once they said they have one. A new one means they opened the game again. */
  session: string | null;
  attempt: string;
  connection: RTCPeerConnection | null;
  channel: RTCDataChannel | null;
  startedAt: number;
  heardAt: number;
  heardByThem: boolean;
  open: boolean;
  retryAt: number;
  retryMs: number;
  /** Descriptions and candidates are applied one after the other. */
  work: Promise<void>;
}

function randomId(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(8)), (byte) => byte.toString(16).padStart(2, '0')).join('');
}

const isShortText = (value: unknown, max: number): value is string => typeof value === 'string' && value.length > 0 && value.length <= max;

/** Another client wrote this. */
export function readDirectSignal(data: unknown): DirectSignal | null {
  if (typeof data !== 'object' || data === null) return null;
  const { type, session, heard, attempt, sdp, candidate } = data as Record<string, unknown>;
  if (type === 'ready') return isShortText(session, 64) ? { type, session, heard: isShortText(heard, 64) ? heard : null } : null;
  if (!isShortText(attempt, 64)) return null;
  if (type === 'offer' || type === 'answer') return isShortText(sdp, MAX_SDP_LENGTH) ? { type, attempt, sdp } : null;
  if (type !== 'candidate' || typeof candidate !== 'object' || candidate === null) return null;
  const { candidate: line, sdpMid, sdpMLineIndex } = candidate as Record<string, unknown>;
  if (typeof line !== 'string' || line.length > MAX_CANDIDATE_LENGTH) return null;
  return {
    type, attempt,
    candidate: {
      candidate: line,
      sdpMid: isShortText(sdpMid, 16) ? sdpMid : null,
      sdpMLineIndex: typeof sdpMLineIndex === 'number' ? sdpMLineIndex : null,
    },
  };
}

/**
 * A direct connection to each person in the game room, for `fast` packets only.
 *
 * Through the call every packet waits in the server's data channel, which stops
 * for about a second when it loses one. Between two browsers a lost packet
 * delays nothing. Where no direct way opens, or it goes silent, `send` says so
 * and the caller uses the call.
 *
 * The one with the smaller id calls, once the other has said that their client
 * knows how to answer. Nobody's address leaves this client before that.
 */
export class GameDirectLinks {
  private readonly session = randomId();
  private readonly links = new Map<string, Link>();
  private readonly timer: ReturnType<typeof setInterval>;
  private closed = false;

  constructor(private readonly options: GameDirectLinksOptions) {
    this.timer = setInterval(() => this.check(), PING_MS);
  }

  /** The people to be connected to, and nobody else. */
  sync(userIds: ReadonlySet<string>): void {
    if (this.closed) return;
    for (const [userId, link] of this.links) {
      if (userIds.has(userId)) continue;
      this.links.delete(userId);
      this.disconnect(link);
    }
    for (const userId of userIds) {
      if (this.links.has(userId)) continue;
      this.links.set(userId, {
        session: null, attempt: '', connection: null, channel: null, startedAt: -Infinity, heardAt: -Infinity,
        heardByThem: false, open: false, retryAt: performance.now() + FIRST_RETRY_MS, retryMs: FIRST_RETRY_MS, work: Promise.resolve(),
      });
      this.sayReady(userId, null);
    }
  }

  isOpen(userId: string): boolean {
    return this.links.get(userId)?.open === true;
  }

  /** False when it has to go through the call. */
  send(userId: string, packet: Uint8Array<ArrayBuffer>): boolean {
    const link = this.links.get(userId);
    if (!link?.open || link.channel?.readyState !== 'open') return false;
    if (link.channel.bufferedAmount <= MAX_WAITING_BYTES) this.put(link.channel, packet);
    return true;
  }

  receive(userId: string, signal: DirectSignal): void {
    const link = this.links.get(userId);
    if (!link || this.closed) return;
    if (signal.type === 'ready') {
      // They can have missed ours. The answer names their session, so it is not answered again.
      if (signal.heard !== this.session) this.sayReady(userId, signal.session);
      if (link.session === signal.session) return;
      link.session = signal.session;
      this.disconnect(link);
      link.retryMs = FIRST_RETRY_MS;
      if (this.calls(userId)) link.retryAt = link.startedAt + MIN_GAP_MS;
      this.checkLink(userId, link);
      return;
    }
    if (signal.type === 'offer') {
      if (this.calls(userId) || performance.now() - link.startedAt < MIN_GAP_MS) return;
      this.connect(userId, link, signal.attempt);
    } else if (signal.attempt !== link.attempt) return;
    const { connection } = link;
    if (!connection) return;
    this.work(link, connection, async () => {
      if (signal.type === 'candidate') return connection.addIceCandidate(signal.candidate);
      await connection.setRemoteDescription({ type: signal.type, sdp: signal.sdp });
      if (signal.type === 'offer') await this.describe(userId, link, connection, 'answer');
    });
  }

  close(): void {
    this.closed = true;
    clearInterval(this.timer);
    for (const link of this.links.values()) this.disconnect(link);
    this.links.clear();
  }

  private sayReady(userId: string, heard: string | null): void {
    this.options.signal(userId, { type: 'ready', session: this.session, heard });
  }

  private calls(userId: string): boolean {
    return this.options.selfId < userId;
  }

  private call(userId: string, link: Link): void {
    const connection = this.connect(userId, link, randomId());
    if (connection) this.work(link, connection, () => this.describe(userId, link, connection, 'offer'));
  }

  private connect(userId: string, link: Link, attempt: string): RTCPeerConnection | null {
    this.disconnect(link);
    let connection: RTCPeerConnection;
    try {
      connection = new RTCPeerConnection({ iceServers: this.options.iceServers() });
    } catch {
      // Turned off in this browser: the call carries the game.
      link.retryAt = Infinity;
      return null;
    }
    // Agreed on both sides, so it opens without another round trip.
    const channel = connection.createDataChannel('game', { negotiated: true, id: 0, ordered: false, maxRetransmits: 0 });
    channel.binaryType = 'arraybuffer';
    Object.assign(link, { attempt, connection, channel, startedAt: performance.now(), heardAt: -Infinity, heardByThem: false, retryAt: Infinity });
    connection.onicecandidate = ({ candidate }) => {
      // In line behind the description, which the other side needs first.
      if (candidate) this.work(link, connection, async () => this.options.signal(userId, { type: 'candidate', attempt, candidate: candidate.toJSON() }));
    };
    channel.onopen = () => { if (link.channel === channel) this.ping(link); };
    channel.onmessage = ({ data }: MessageEvent<unknown>) => {
      if (link.channel !== channel || !(data instanceof ArrayBuffer)) return;
      const packet = new Uint8Array(data);
      link.heardAt = performance.now();
      if (packet[0] !== FORMAT_PING) {
        this.options.onPacket(userId, packet);
        return;
      }
      const first = !link.heardByThem;
      link.heardByThem = packet[1] === 1;
      // Theirs came first: say at once that it works, instead of at the next ping.
      if (first) this.ping(link);
      this.update(link);
    };
    return connection;
  }

  private async describe(userId: string, link: Link, connection: RTCPeerConnection, type: 'offer' | 'answer'): Promise<void> {
    await connection.setLocalDescription();
    const sdp = connection.localDescription?.sdp;
    if (sdp && link.connection === connection) this.options.signal(userId, { type, attempt: link.attempt, sdp });
  }

  private work(link: Link, connection: RTCPeerConnection, step: () => Promise<void>): void {
    link.work = link.work
      .then(() => (link.connection === connection ? step() : undefined))
      // Closed under it, or a description this browser cannot use: the next attempt decides.
      .catch(() => {});
  }

  private put(channel: RTCDataChannel, packet: Uint8Array<ArrayBuffer>): void {
    // The channel can close between its last event and this.
    try { channel.send(packet); } catch { /* The silence that follows is noticed. */ }
  }

  private hears(link: Link): boolean {
    return performance.now() - link.heardAt < SILENT_MS;
  }

  private ping(link: Link): void {
    if (link.channel?.readyState === 'open') this.put(link.channel, Uint8Array.of(FORMAT_PING, this.hears(link) ? 1 : 0));
  }

  private update(link: Link): void {
    const open = link.channel?.readyState === 'open' && this.hears(link) && link.heardByThem;
    if (open) link.retryMs = FIRST_RETRY_MS;
    if (open === link.open) return;
    link.open = open;
    this.options.onChange();
  }

  private check(): void {
    for (const [userId, link] of this.links) {
      this.ping(link);
      this.update(link);
      this.checkLink(userId, link);
    }
  }

  private checkLink(userId: string, link: Link): void {
    const now = performance.now();
    if (link.connection && !link.open && this.calls(userId)) {
      const failed = link.connection.connectionState === 'failed' || link.channel?.readyState === 'closed';
      if (failed || now - Math.max(link.startedAt, link.heardAt) > ATTEMPT_MS) {
        this.disconnect(link);
        this.retryLater(link);
      }
    }
    if (now < link.retryAt) return;
    if (link.session !== null) return this.call(userId, link);
    // Nothing heard yet: an older client, or the call was reconnecting when it was said.
    this.sayReady(userId, null);
    this.retryLater(link);
  }

  private retryLater(link: Link): void {
    link.retryAt = performance.now() + link.retryMs;
    link.retryMs = Math.min(link.retryMs * 2, MAX_RETRY_MS);
  }

  private disconnect(link: Link): void {
    const { connection, open } = link;
    Object.assign(link, { connection: null, channel: null, attempt: '', open: false, heardByThem: false, retryAt: Infinity });
    connection?.close();
    if (open && !this.closed) this.options.onChange();
  }
}
