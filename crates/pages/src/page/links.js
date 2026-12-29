/**
 * Connects players directly, for the fast messages of a game.
 *
 * It is shorter where two are closer to each other than to the server. Where no direct way
 * opens, or it goes silent, `send` says so and the server carries the message. Both ends
 * have to understand this: the clients in `packages/` do the same.
 */

const PING_MS = 250;
/** Silence after which messages go through the server again, until something is heard. */
const SILENT_MS = 1_500;
/** How long an attempt may take, and a link stay silent, before a new one. */
const ATTEMPT_MS = 10_000;
/** Between two attempts, whoever asks: a connection costs memory and a port. */
const MIN_GAP_MS = 1_000;
const FIRST_RETRY_MS = 5_000;
const MAX_RETRY_MS = 60_000;
/** A message that finds this much waiting is dropped: a newer one follows. */
const MAX_WAITING_BYTES = 1_200;
const MAX_NAME_LENGTH = 64;
const MAX_SDP_LENGTH = 12_000;
const MAX_CANDIDATE_LENGTH = 1_000;
/** The first byte of everything on a direct way. The second of a ping says whether the other one is heard. */
const FORMAT_BINARY = 0;
const FORMAT_TEXT = 1;
const FORMAT_PING = 2;

const randomId = () => Array.from(
  crypto.getRandomValues(new Uint8Array(8)),
  (byte) => byte.toString(16).padStart(2, '0'),
).join('');

const isShortText = (value, max) => typeof value === 'string' && value.length > 0 && value.length <= max;

/** Reads what another client wrote. Whatever is not as it should be is nothing. */
function readSignal(data) {
  if (typeof data !== 'object' || data === null) {
    return null;
  }
  const { type, session, heard, attempt, sdp, candidate } = data;
  if (type === 'ready') {
    return isShortText(session, MAX_NAME_LENGTH)
      ? { type, session, heard: isShortText(heard, MAX_NAME_LENGTH) ? heard : null }
      : null;
  }
  if (!isShortText(attempt, MAX_NAME_LENGTH)) {
    return null;
  }
  if (type === 'offer' || type === 'answer') {
    return isShortText(sdp, MAX_SDP_LENGTH) ? { type, attempt, sdp } : null;
  }
  if (type !== 'candidate' || typeof candidate !== 'object' || candidate === null) {
    return null;
  }
  const { candidate: line, sdpMid, sdpMLineIndex } = candidate;
  if (typeof line !== 'string' || line.length > MAX_CANDIDATE_LENGTH) {
    return null;
  }
  return {
    type,
    attempt,
    candidate: {
      candidate: line,
      sdpMid: isShortText(sdpMid, 16) ? sdpMid : null,
      sdpMLineIndex: typeof sdpMLineIndex === 'number' ? sdpMLineIndex : null,
    },
  };
}

/**
 * A direct connection to each person in a game.
 *
 * The one with the smaller id calls, once the other has said that they know how to answer.
 * Nobody's address leaves this client before that.
 */
class Links {
  #session = randomId();
  #links = new Map();
  #timer = setInterval(() => this.#check(), PING_MS);
  #isClosed = false;
  #options;

  /**
   * @param options `selfId`, `iceServers()`, `signal(id, signal)` that arrives in order,
   *   `onPacket(id, bytes)`, and `onChange()` when somebody became reachable directly or
   *   stopped being.
   */
  constructor(options) {
    this.#options = options;
  }

  /** The people to be connected to, and nobody else. */
  sync(ids) {
    if (this.#isClosed) {
      return;
    }
    for (const [id, link] of this.#links) {
      if (!ids.has(id)) {
        this.#links.delete(id);
        this.#disconnect(link);
      }
    }
    for (const id of ids) {
      if (!this.#links.has(id)) {
        this.#links.set(id, {
          // The `Links` of the other one, once they said they have some. New ones mean that
          // they opened the game again.
          session: null,
          attempt: '',
          connection: null,
          channel: null,
          startedAt: -Infinity,
          heardAt: -Infinity,
          isHeardByThem: false,
          isOpen: false,
          retryAt: performance.now() + FIRST_RETRY_MS,
          retryMs: FIRST_RETRY_MS,
          // Descriptions and candidates are applied one after the other.
          work: Promise.resolve(),
        });
        this.#sayReady(id, null);
      }
    }
  }

  isOpen(id) {
    return this.#links.get(id)?.isOpen === true;
  }

  /** False when it has to go through the server. */
  send(id, packet) {
    const link = this.#links.get(id);
    if (!link?.isOpen || link.channel?.readyState !== 'open') {
      return false;
    }
    if (link.channel.bufferedAmount <= MAX_WAITING_BYTES) {
      this.#put(link.channel, packet);
    }
    return true;
  }

  receive(id, signal) {
    const link = this.#links.get(id);
    if (!link || this.#isClosed) {
      return;
    }
    if (signal.type === 'ready') {
      this.#hearReady(id, link, signal);
      return;
    }
    if (signal.type === 'offer') {
      if (this.#calls(id) || performance.now() - link.startedAt < MIN_GAP_MS) {
        return;
      }
      this.#connect(id, link, signal.attempt);
    } else if (signal.attempt !== link.attempt) {
      return;
    }
    const { connection } = link;
    if (!connection) {
      return;
    }
    this.#work(link, connection, async () => {
      if (signal.type === 'candidate') {
        await connection.addIceCandidate(signal.candidate);
        return;
      }
      await connection.setRemoteDescription({ type: signal.type, sdp: signal.sdp });
      if (signal.type === 'offer') {
        await this.#describe(id, link, connection, 'answer');
      }
    });
  }

  close() {
    this.#isClosed = true;
    clearInterval(this.#timer);
    for (const link of this.#links.values()) {
      this.#disconnect(link);
    }
    this.#links.clear();
  }

  #hearReady(id, link, signal) {
    // They can have missed ours. The answer names their session, so it is not answered again.
    if (signal.heard !== this.#session) {
      this.#sayReady(id, signal.session);
    }
    if (link.session === signal.session) {
      return;
    }
    link.session = signal.session;
    this.#disconnect(link);
    link.retryMs = FIRST_RETRY_MS;
    if (this.#calls(id)) {
      link.retryAt = link.startedAt + MIN_GAP_MS;
    }
    this.#checkLink(id, link);
  }

  #sayReady(id, heard) {
    this.#options.signal(id, { type: 'ready', session: this.#session, heard });
  }

  #calls(id) {
    return this.#options.selfId < id;
  }

  #call(id, link) {
    const connection = this.#connect(id, link, randomId());
    if (connection) {
      this.#work(link, connection, () => this.#describe(id, link, connection, 'offer'));
    }
  }

  #connect(id, link, attempt) {
    this.#disconnect(link);
    let connection;
    try {
      connection = new RTCPeerConnection({ iceServers: this.#options.iceServers() });
    } catch {
      // The server carries the game.
      link.retryAt = Infinity;
      return null;
    }
    // Agreed on both sides, so it opens without another round trip.
    const channel = connection.createDataChannel('game', {
      negotiated: true, id: 0, ordered: false, maxRetransmits: 0,
    });
    channel.binaryType = 'arraybuffer';
    Object.assign(link, {
      attempt,
      connection,
      channel,
      startedAt: performance.now(),
      heardAt: -Infinity,
      isHeardByThem: false,
      retryAt: Infinity,
    });
    connection.onicecandidate = ({ candidate }) => {
      if (candidate) {
        // In line behind the description, which the other side needs first.
        this.#work(link, connection, async () => {
          this.#options.signal(id, { type: 'candidate', attempt, candidate: candidate.toJSON() });
        });
      }
    };
    channel.onopen = () => {
      if (link.channel === channel) {
        this.#ping(link);
      }
    };
    channel.onmessage = ({ data }) => {
      if (link.channel === channel && data instanceof ArrayBuffer) {
        this.#hear(id, link, new Uint8Array(data));
      }
    };
    return connection;
  }

  #hear(id, link, packet) {
    link.heardAt = performance.now();
    if (packet[0] !== FORMAT_PING) {
      this.#options.onPacket(id, packet);
      return;
    }
    const isFirst = !link.isHeardByThem;
    link.isHeardByThem = packet[1] === 1;
    if (isFirst) {
      // Theirs came first: say at once that it works, instead of at the next ping.
      this.#ping(link);
    }
    this.#update(link);
  }

  async #describe(id, link, connection, type) {
    await connection.setLocalDescription();
    const sdp = connection.localDescription?.sdp;
    if (sdp && link.connection === connection) {
      this.#options.signal(id, { type, attempt: link.attempt, sdp });
    }
  }

  #work(link, connection, step) {
    link.work = link.work
      .then(() => (link.connection === connection ? step() : undefined))
      // Closed under it, or a description that cannot be used: the next attempt decides.
      .catch(() => {});
  }

  #put(channel, packet) {
    try {
      channel.send(packet);
    } catch {
      // It closed between its last event and this. The silence that follows is noticed.
    }
  }

  #isHeard(link) {
    return performance.now() - link.heardAt < SILENT_MS;
  }

  #ping(link) {
    if (link.channel?.readyState === 'open') {
      this.#put(link.channel, Uint8Array.of(FORMAT_PING, this.#isHeard(link) ? 1 : 0));
    }
  }

  #update(link) {
    const isOpen = link.channel?.readyState === 'open' && this.#isHeard(link) && link.isHeardByThem;
    if (isOpen) {
      link.retryMs = FIRST_RETRY_MS;
    }
    if (isOpen !== link.isOpen) {
      link.isOpen = isOpen;
      this.#options.onChange();
    }
  }

  #check() {
    for (const [id, link] of this.#links) {
      this.#ping(link);
      this.#update(link);
      this.#checkLink(id, link);
    }
  }

  #checkLink(id, link) {
    const now = performance.now();
    if (link.connection && !link.isOpen && this.#calls(id)) {
      const hasFailed = link.connection.connectionState === 'failed' || link.channel?.readyState === 'closed';
      if (hasFailed || now - Math.max(link.startedAt, link.heardAt) > ATTEMPT_MS) {
        this.#disconnect(link);
        this.#retryLater(link);
      }
    }
    if (now < link.retryAt) {
      return;
    }
    if (link.session !== null) {
      this.#call(id, link);
      return;
    }
    // Nothing heard yet: another client, or the server was away when it was said.
    this.#sayReady(id, null);
    this.#retryLater(link);
  }

  #retryLater(link) {
    link.retryAt = performance.now() + link.retryMs;
    link.retryMs = Math.min(link.retryMs * 2, MAX_RETRY_MS);
  }

  #disconnect(link) {
    const { connection, isOpen } = link;
    Object.assign(link, {
      connection: null, channel: null, attempt: '', isOpen: false, isHeardByThem: false, retryAt: Infinity,
    });
    connection?.close();
    if (isOpen && !this.#isClosed) {
      this.#options.onChange();
    }
  }
}
