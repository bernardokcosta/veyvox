import type {
  GameRealtimeErrorCode,
  VeyvoxGameBridgeClientMessage,
  VeyvoxGameBridgeHostMessage,
} from '@veyvox/shared/src/games';
import { DirectWay } from './DirectWay';
import type { FromWorker, ToWorker } from './messages';
import type { NoAdmission, People } from './session';
import type { Admission } from './transport';
import { MAX_FAST_BYTES, MAX_RELIABLE_BYTES } from './wire';

type SendMessage = Extract<VeyvoxGameBridgeClientMessage, { type: 'game:realtime_send' }>;

export interface GameChannelOptions {
  selfId: string;
  /** The version of the game in this room may connect players in real time. */
  isPermitted: boolean;
  /** An admin allowed that players see each other's address. */
  isDirectPermitted: boolean;
  /** To the page of the game. */
  post: (message: VeyvoxGameBridgeHostMessage, transfer?: Transferable[]) => void;
  /** Whether we are in the call the game belongs to. */
  isInCall: () => boolean;
  /** Asks the server to let us in. */
  admit: () => Promise<Admission | NoAdmission>;
  people: () => People;
  /** Leaves the game some of the upload for as long as it is connected. Returns what ends it. */
  holdShareBack: () => () => void;
  createWorker?: () => Worker;
}

const createWorker = (): Worker => new Worker(new URL('./channel.worker.ts', import.meta.url), { type: 'module' });

/**
 * The page's end of a game's connection to the other players and to its rules on the
 * server. The connection itself is in a worker. A game that asks for a port talks to
 * the worker, and nothing of its traffic passes through here; for older games, and
 * where players are connected directly, this hands it on.
 */
export class GameChannel {
  private worker: Worker | null = null;
  /** Our end, unless the game has it. */
  private port: MessagePort | null = null;
  private direct: DirectWay | null = null;
  private freeShare: (() => void) | null = null;

  constructor(private readonly options: GameChannelOptions) {}

  open(requestId: string, wantsPort: boolean): void {
    if (!this.options.isPermitted) {
      this.answer(requestId, 'not_permitted');
      return;
    }
    if (!this.options.isInCall()) {
      this.answer(requestId, 'closed');
      return;
    }
    if (this.worker && !wantsPort) {
      this.answer(requestId);
      this.tell({ type: 'repeat' });
      return;
    }

    // The page of the game started over, and its port went with the old one.
    this.stop();
    const { port1: inner, port2: outer } = new MessageChannel();
    this.direct = this.options.isDirectPermitted ? this.createDirect(outer) : null;
    const game = this.direct?.port ?? outer;
    if (wantsPort) {
      this.answer(requestId, undefined, [game]);
    } else {
      this.answer(requestId);
      this.port = game;
      game.onmessage = ({ data }: MessageEvent<VeyvoxGameBridgeHostMessage>) => {
        const isBytes = data.type === 'host:realtime_message' && typeof data.data !== 'string';
        this.options.post(data, isBytes ? [data.data as ArrayBuffer] : []);
      };
    }

    this.worker = (this.options.createWorker ?? createWorker)();
    this.worker.onmessage = ({ data }: MessageEvent<FromWorker>) => this.hear(data);
    const start: ToWorker = {
      type: 'start',
      origin: window.location.origin,
      people: this.options.people(),
      port: inner,
    };
    this.worker.postMessage(start, [inner]);
    this.freeShare = this.options.holdShareBack();
  }

  send(message: SendMessage): void {
    if (!this.port) {
      const code = this.options.isPermitted ? 'closed' : 'not_permitted';
      this.options.post({ type: 'host:realtime_error', code });
      return;
    }
    const bytes = typeof message.data === 'string' || ArrayBuffer.isView(message.data) ? [] : [message.data];
    this.port.postMessage(message, bytes);
  }

  /** Names or pictures changed, or somebody came. */
  updatePeople(): void {
    this.tell({ type: 'people', people: this.options.people() });
  }

  /** Ends it. The game can open it again. */
  close(): void {
    if (!this.worker) {
      return;
    }
    const port = this.port;
    this.stop();
    if (port) {
      this.options.post({ type: 'host:realtime_state', state: 'closed', congested: false });
    }
  }

  private stop(): void {
    // The worker says goodbye to the game and to the server, and ends by itself.
    this.tell({ type: 'close' });
    if (this.port) {
      this.port.onmessage = null;
    }
    this.direct?.close();
    this.freeShare?.();
    this.freeShare = null;
    this.worker = null;
    this.port = null;
    this.direct = null;
  }

  private tell(message: ToWorker): void {
    this.worker?.postMessage(message);
  }

  private hear(message: FromWorker): void {
    if (message.type === 'signal') {
      this.direct?.receive(message.from, message.signal);
      return;
    }
    const worker = this.worker;
    void this.admit().then((admission) => {
      if (this.worker === worker) {
        this.direct?.setStun(typeof admission === 'string' ? undefined : admission.stun);
        this.tell({ type: 'admission', admission });
      }
    });
  }

  private async admit(): Promise<Admission | NoAdmission> {
    if (!this.options.isInCall()) {
      return 'closed';
    }
    return this.options.admit().catch((): NoAdmission => 'later');
  }

  private createDirect(server: MessagePort): DirectWay {
    return new DirectWay({
      selfId: this.options.selfId,
      server,
      signal: (to, signal) => this.tell({ type: 'signal', to, signal }),
    });
  }

  private answer(requestId: string, code?: GameRealtimeErrorCode, ports: MessagePort[] = []): void {
    this.options.post({
      type: 'host:realtime_opened',
      requestId,
      ok: code === undefined,
      selfId: this.options.selfId,
      maxFastBytes: MAX_FAST_BYTES,
      maxReliableBytes: MAX_RELIABLE_BYTES,
      ...(code === undefined ? {} : { code }),
    }, ports);
  }
}
