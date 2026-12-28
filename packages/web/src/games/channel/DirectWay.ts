import type {
  GameRealtimePeer,
  VeyvoxGameBridgeClientMessage,
  VeyvoxGameBridgeHostMessage,
} from '@veyvox/shared/src/games';
import { GameDirectLinks, readDirectSignal, type DirectSignal } from './GameDirectLinks';
import { bytesOf, MOST_FAST_BYTES, type Bytes } from './wire';

type SendMessage = Extract<VeyvoxGameBridgeClientMessage, { type: 'game:realtime_send' }>;

const FORMAT_BINARY = 0;
const FORMAT_TEXT = 1;

export interface DirectWayOptions {
  selfId: string;
  /** To the worker with the connection to the server. */
  server: MessagePort;
  signal: (to: string, signal: DirectSignal) => void;
}

function pack(isText: boolean, bytes: Uint8Array): Bytes {
  const packet = new Uint8Array(1 + bytes.byteLength);
  packet[0] = isText ? FORMAT_TEXT : FORMAT_BINARY;
  packet.set(bytes, 1);
  return packet;
}

/**
 * Stands between a game and the server where an admin allowed that players are
 * connected directly. Fast messages take the direct way to whoever has one; all the
 * rest goes on to the server. Browsers have these connections only in a page, not in a
 * worker.
 */
export class DirectWay {
  /** What the game talks to. */
  readonly port: MessagePort;
  private readonly inner: MessagePort;
  private readonly links: GameDirectLinks;
  private stun: string | undefined;
  private peers: Extract<VeyvoxGameBridgeHostMessage, { type: 'host:realtime_peers' }> | null = null;

  constructor(private readonly options: DirectWayOptions) {
    const { port1, port2 } = new MessageChannel();
    this.inner = port1;
    this.port = port2;
    this.links = new GameDirectLinks({
      selfId: options.selfId,
      iceServers: () => (this.stun ? [{ urls: this.stun }] : []),
      signal: options.signal,
      onPacket: (from, packet) => this.deliver(from, packet),
      onChange: () => this.postPeers(),
    });

    this.inner.onmessage = ({ data }: MessageEvent<VeyvoxGameBridgeClientMessage | null>) => {
      if (data?.type === 'game:realtime_send' && data.channel === 'fast') {
        this.sendFast(data);
      } else if (data) {
        options.server.postMessage(data);
      }
    };
    options.server.onmessage = ({ data }: MessageEvent<VeyvoxGameBridgeHostMessage>) => this.fromServer(data);
  }

  setStun(stun: string | undefined): void {
    this.stun = stun;
  }

  receive(from: string, data: unknown): void {
    const signal = readDirectSignal(data);
    if (signal) {
      this.links.receive(from, signal);
    }
  }

  close(): void {
    this.links.close();
    this.inner.onmessage = null;
  }

  private sendFast(message: SendMessage): void {
    const to = message.to === 'all' ? this.others() : message.to;
    const content = bytesOf(message.data);
    if (!Array.isArray(to) || !content || content.bytes.byteLength > MOST_FAST_BYTES) {
      this.options.server.postMessage(message);
      return;
    }

    const packet = pack(content.isText, content.bytes);
    const rest = to.filter((userId) => !this.links.send(userId, packet));
    if (rest.length > 0) {
      this.options.server.postMessage({ ...message, to: rest });
    }
  }

  private others(): string[] {
    return this.peers?.peers.filter(({ connected }) => connected).map(({ userId }) => userId) ?? [];
  }

  private fromServer(message: VeyvoxGameBridgeHostMessage): void {
    if (message.type === 'host:realtime_peers') {
      this.peers = message;
      this.links.sync(new Set(this.others()));
      this.postPeers();
      return;
    }
    const isBytes = message.type === 'host:realtime_message' && typeof message.data !== 'string';
    this.inner.postMessage(message, isBytes ? [message.data as ArrayBuffer] : []);
  }

  private postPeers(): void {
    if (this.peers) {
      const peers: GameRealtimePeer[] = this.peers.peers.map((peer) => (
        this.links.isOpen(peer.userId) ? { ...peer, direct: true } : peer
      ));
      this.inner.postMessage({ ...this.peers, peers });
    }
  }

  private deliver(from: string, packet: Uint8Array): void {
    const isKnown = this.peers?.peers.some(({ userId }) => userId === from);
    if (!isKnown || packet.byteLength > 1 + MOST_FAST_BYTES) {
      return;
    }
    const body = packet.slice(1);
    const data = packet[0] === FORMAT_TEXT ? new TextDecoder().decode(body) : body.buffer as ArrayBuffer;
    const message: VeyvoxGameBridgeHostMessage = { type: 'host:realtime_message', from, channel: 'fast', data };
    this.inner.postMessage(message, typeof data === 'string' ? [] : [data]);
  }
}
