import { frame, FrameReader, type Way } from './wire';

/** What the server gives somebody who may play, see `crates/services/src/play.rs`. */
export interface Admission {
  /** Where to connect with WebTransport. The ticket is in it. */
  url: string;
  /** The SHA-256 of the certificate there, in base64. */
  certificate: string;
  /** The WebSocket for networks without UDP. The ticket is the first message. */
  relay: string;
  ticket: string;
  /** Who tells the client its address, if players may be connected directly. */
  stun?: string;
}

export interface Transport {
  send(message: Uint8Array, way: Way): void;
  /** Whether fast messages wait here, so that more of them would only arrive later. */
  isBehind(): boolean;
  close(): void;
}

export interface TransportEvents {
  /** The bytes are only good until this returns. */
  onMessage(message: Uint8Array, way: Way): void;
  /** It ended by itself. */
  onEnd(): void;
}

/** Fast messages that may wait. The network is behind; more would arrive too late. */
const MOST_FAST_WAITING = 4;
/**
 * Fast messages older than this are thrown away before they are sent. After the network
 * stood still for 0.7 s, 95 % of the inputs then took 129 ms, and 153 to 268 ms without
 * it (120 ms there and back, 5 % loss). `congestionControl: 'default'` took over 400.
 */
const FAST_KEPT_MS = 100;
/** What may wait on a WebSocket before fast messages are dropped, in bytes. */
const MOST_RELAY_WAITING = 8 * 1024;
/** Reliable messages that wait, in bytes. Behind that the connection is as good as gone. */
const MOST_RELIABLE_WAITING = 1024 * 1024;

const WAY_FAST = 0;
const WAY_RELIABLE = 1;

export const hasWebTransport = (): boolean => typeof WebTransport !== 'undefined';

/** The parts that the standard renamed and browsers have under one name or both. */
interface Datagrams {
  readable: ReadableStream<Uint8Array>;
  writable?: WritableStream<Uint8Array>;
  createWritable?: () => WritableStream<Uint8Array>;
  maxDatagramSize?: number;
  outgoingMaxAge?: number | null;
}

/** Connects over QUIC. Fails when nobody answers within `patienceMs`. */
export async function connectDirectly(
  admission: Admission,
  events: TransportEvents,
  patienceMs: number,
): Promise<Transport> {
  const value = Uint8Array.from(atob(admission.certificate), (letter) => letter.charCodeAt(0));
  const connection = new WebTransport(admission.url, {
    serverCertificateHashes: [{ algorithm: 'sha-256', value }],
    congestionControl: 'low-latency',
  });
  // Every promise of a connection that fails is rejected, also those nobody waits for.
  connection.closed.catch(() => {});

  const timer = setTimeout(() => connection.close(), patienceMs);
  let stream: ReadableStreamReadResult<WebTransportBidirectionalStream>;
  try {
    await connection.ready;
    stream = await connection.incomingBidirectionalStreams.getReader().read();
  } finally {
    clearTimeout(timer);
  }
  if (stream.done) {
    throw new Error('the server opened no stream');
  }

  const datagrams = connection.datagrams as unknown as Datagrams;
  datagrams.outgoingMaxAge = FAST_KEPT_MS;
  const fast = (datagrams.createWritable?.() ?? datagrams.writable!).getWriter();
  const reliable = (stream.value.writable as WritableStream<Uint8Array>).getWriter();
  let fastWaiting = 0;
  let reliableWaiting = 0;
  let isOver = false;

  const end = () => {
    if (!isOver) {
      isOver = true;
      connection.close();
      events.onEnd();
    }
  };
  const writeReliable = (message: Uint8Array) => {
    const bytes = frame(message);
    if (reliableWaiting + bytes.byteLength > MOST_RELIABLE_WAITING) {
      end();
      return;
    }
    reliableWaiting += bytes.byteLength;
    void reliable.write(bytes).then(() => { reliableWaiting -= bytes.byteLength; }, end);
  };

  const readDatagrams = async () => {
    const reader = datagrams.readable.getReader();
    for (let next = await reader.read(); !next.done; next = await reader.read()) {
      events.onMessage(next.value, 'fast');
    }
  };
  const readStream = async () => {
    const reader = (stream.value!.readable as ReadableStream<Uint8Array>).getReader();
    const frames = new FrameReader();
    for (let next = await reader.read(); !next.done; next = await reader.read()) {
      for (const message of frames.read(next.value)) {
        events.onMessage(message, 'reliable');
      }
    }
  };
  void readDatagrams().then(end, end);
  void readStream().then(end, end);

  return {
    send(message, way) {
      if (isOver) {
        return;
      }
      if (way === 'reliable' || message.byteLength > (datagrams.maxDatagramSize ?? Infinity)) {
        writeReliable(message);
        return;
      }
      if (fastWaiting >= MOST_FAST_WAITING) {
        return;
      }
      fastWaiting += 1;
      const done = () => { fastWaiting -= 1; };
      void fast.write(message).then(done, done);
    },
    isBehind: () => fastWaiting > 1,
    close() {
      isOver = true;
      connection.close();
    },
  };
}

/** Connects through the server, over a WebSocket. */
export function connectThroughServer(
  admission: Admission,
  origin: string,
  events: TransportEvents,
  patienceMs: number,
): Promise<Transport> {
  const url = new URL(admission.relay, origin);
  url.protocol = url.protocol === 'http:' ? 'ws:' : 'wss:';
  const socket = new WebSocket(url);
  socket.binaryType = 'arraybuffer';

  return new Promise((resolve, reject) => {
    let isOpen = false;
    const timer = setTimeout(() => socket.close(), patienceMs);
    const transport: Transport = {
      send(message, way) {
        if (socket.readyState !== WebSocket.OPEN) {
          return;
        }
        if (way === 'fast' && socket.bufferedAmount > MOST_RELAY_WAITING) {
          return;
        }
        const bytes = new Uint8Array(1 + message.byteLength);
        bytes[0] = way === 'fast' ? WAY_FAST : WAY_RELIABLE;
        bytes.set(message, 1);
        socket.send(bytes);
        if (socket.bufferedAmount > MOST_RELIABLE_WAITING) {
          socket.close();
        }
      },
      isBehind: () => socket.bufferedAmount > MOST_RELAY_WAITING / 2,
      close() {
        socket.onclose = null;
        socket.onmessage = null;
        socket.close();
      },
    };

    socket.onopen = () => {
      socket.send(admission.ticket);
    };
    socket.onmessage = ({ data }: MessageEvent<ArrayBuffer>) => {
      if (!isOpen) {
        // A ticket that is not good gets no answer.
        isOpen = true;
        clearTimeout(timer);
        resolve(transport);
      }
      const way = new Uint8Array(data, 0, 1)[0] === WAY_FAST ? 'fast' : 'reliable';
      events.onMessage(new Uint8Array(data, 1), way);
    };
    socket.onclose = () => {
      clearTimeout(timer);
      if (isOpen) {
        events.onEnd();
      } else {
        reject(new Error('the server does not take the connection'));
      }
    };
  });
}
