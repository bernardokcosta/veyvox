/**
 * What goes between a client and `veyvox-play`, see `crates/play/src/wire.rs`.
 *
 * A message is one byte that says what it is, one byte that says to or from whom, and
 * what the game wants. `fast` ones go as datagrams, which may get lost; `reliable` ones
 * on a stream, with their length in four bytes before them, lowest first.
 */

/** What a fast message is told it may carry. That much fits every network. */
export const MAX_FAST_BYTES = 1100;
/** What is taken anyway, from games made when this was the limit. */
export const MOST_FAST_BYTES = 1200;
export const MAX_RELIABLE_BYTES = 16 * 1024;
export const MAX_MESSAGES_PER_SECOND = 400;
export const MAX_BYTES_PER_SECOND = 512 * 1024;

export const EVERYBODY = 255;
export const GAME = 254;

const PING = 0;
const BYTES = 1;
const ROSTER = 2;
const TEXT = 3;
const SIGNAL = 4;
const PING_LENGTH = 9;
const LENGTH_BYTES = 4;
/** The way, the header and what a message carries. */
const MAX_FRAME_BYTES = 3 + MAX_RELIABLE_BYTES;

export type Way = 'fast' | 'reliable';
export type Bytes = Uint8Array<ArrayBuffer>;
/** What a game sends and gets. */
export type Data = string | ArrayBuffer;

export interface Roster {
  /** One's own. */
  seat: number;
  /** Steps per second, if the rules of the game are calculated on the server. */
  ticksPerSecond?: number;
  players: { seat: number; userId: string; connected: boolean }[];
}

export type Message =
  | { type: 'pong'; sentAt: number }
  | { type: 'roster'; roster: Roster }
  | { type: 'data'; from: number; data: Data }
  | { type: 'signal'; from: number; signal: unknown };

const encoder = new TextEncoder();
const decoder = new TextDecoder();

function isArrayBuffer(value: unknown): value is ArrayBuffer {
  // From another page, so `instanceof` does not know it.
  return Object.prototype.toString.call(value) === '[object ArrayBuffer]';
}

/** What a game gave as bytes, or null when it is neither text nor bytes. */
export function bytesOf(data: unknown): { isText: boolean; bytes: Uint8Array } | null {
  if (typeof data === 'string') {
    return { isText: true, bytes: encoder.encode(data) };
  }
  if (isArrayBuffer(data)) {
    return { isText: false, bytes: new Uint8Array(data) };
  }
  if (ArrayBuffer.isView(data)) {
    return { isText: false, bytes: new Uint8Array(data.buffer, data.byteOffset, data.byteLength) };
  }
  return null;
}

function withHeader(kind: number, to: number, payload: Uint8Array): Bytes {
  const message = new Uint8Array(2 + payload.byteLength);
  message[0] = kind;
  message[1] = to;
  message.set(payload, 2);
  return message;
}

export function writeData(to: number, isText: boolean, payload: Uint8Array): Bytes {
  return withHeader(isText ? TEXT : BYTES, to, payload);
}

export function writeSignal(to: number, signal: unknown): Bytes {
  return withHeader(SIGNAL, to, encoder.encode(JSON.stringify(signal)));
}

export function writePing(now: number): Bytes {
  const message = new Uint8Array(PING_LENGTH);
  message[0] = PING;
  new DataView(message.buffer).setFloat64(1, now, true);
  return message;
}

/** What the server sent, or null for something newer than this client. */
export function readMessage(message: Uint8Array): Message | null {
  switch (message[0]) {
    case PING: {
      const view = new DataView(message.buffer, message.byteOffset, message.byteLength);
      return { type: 'pong', sentAt: view.getFloat64(1, true) };
    }
    case ROSTER:
      return { type: 'roster', roster: JSON.parse(decoder.decode(message.subarray(1))) as Roster };
    case BYTES:
      return { type: 'data', from: message[1]!, data: message.slice(2).buffer as ArrayBuffer };
    case TEXT:
      return { type: 'data', from: message[1]!, data: decoder.decode(message.subarray(2)) };
    case SIGNAL:
      return readSignal(message);
    default:
      return null;
  }
}

/** Another client wrote it, so it may be anything. */
function readSignal(message: Uint8Array): Message | null {
  try {
    const signal: unknown = JSON.parse(decoder.decode(message.subarray(2)));
    return { type: 'signal', from: message[1]!, signal };
  } catch {
    return null;
  }
}

/** A message with its length before it. */
export function frame(message: Uint8Array): Bytes {
  const bytes = new Uint8Array(LENGTH_BYTES + message.byteLength);
  new DataView(bytes.buffer).setUint32(0, message.byteLength, true);
  bytes.set(message, LENGTH_BYTES);
  return bytes;
}

/** Takes a stream apart, however the network cut it. */
export class FrameReader {
  private waiting: Uint8Array = new Uint8Array(0);

  /** The messages that are whole now. */
  *read(chunk: Uint8Array): Generator<Uint8Array> {
    let bytes = chunk;
    if (this.waiting.byteLength > 0) {
      bytes = new Uint8Array(this.waiting.byteLength + chunk.byteLength);
      bytes.set(this.waiting);
      bytes.set(chunk, this.waiting.byteLength);
    }

    let at = 0;
    while (bytes.byteLength - at >= LENGTH_BYTES) {
      const length = new DataView(bytes.buffer, bytes.byteOffset + at, LENGTH_BYTES).getUint32(0, true);
      if (length > MAX_FRAME_BYTES) {
        throw new RangeError(`a frame of ${length} bytes`);
      }
      const start = at + LENGTH_BYTES;
      if (bytes.byteLength < start + length) {
        break;
      }
      at = start + length;
      yield bytes.subarray(start, at);
    }
    this.waiting = bytes.subarray(at);
  }
}
