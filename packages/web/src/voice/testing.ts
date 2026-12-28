import type { Device, types } from 'mediasoup-client';
import type { MediaEvent, MediaRequest, Source } from '@veyvox/shared/src/protocol';
import { CallMedia, type CallMediaState, type Outgoing } from './callMedia';
import type { ParticipantInfo } from './participants';

/** Stand-ins for the browser's media and for the server, for tests. */

export class FakeTrack extends EventTarget {
  enabled = true;
  readyState: MediaStreamTrackState = 'live';
  contentHint = '';
  constructor(readonly kind: 'audio' | 'video', readonly id: string, public settings: MediaTrackSettings = {}) {
    super();
  }
  stop(): void {
    this.readyState = 'ended';
  }
  /** The source went away: unlike `stop()`, this tells. */
  end(): void {
    this.readyState = 'ended';
    this.dispatchEvent(new Event('ended'));
  }
  getSettings(): MediaTrackSettings {
    return this.settings;
  }
  async applyConstraints(): Promise<void> {}
}

let tracks = 0;
export function fakeTrack(kind: 'audio' | 'video' = 'audio', settings?: MediaTrackSettings): MediaStreamTrack {
  tracks += 1;
  return new FakeTrack(kind, `${kind}-${tracks}`, settings) as unknown as MediaStreamTrack;
}

/** Ends a track the way a browser does when its device or window is gone. */
export function endTrack(track: MediaStreamTrack): void {
  (track as unknown as FakeTrack).end();
}

export function fakeStream(...tracks: MediaStreamTrack[]): MediaStream {
  return {
    getTracks: () => tracks,
    getVideoTracks: () => tracks.filter(({ kind }) => kind === 'video'),
    getAudioTracks: () => tracks.filter(({ kind }) => kind === 'audio'),
  } as unknown as MediaStream;
}

export class FakeSender {
  parameters: { encodings: Record<string, unknown>[]; degradationPreference?: string };
  constructor(encodings: Record<string, unknown>[]) {
    this.parameters = { encodings: encodings.map((encoding) => ({ ...encoding })) };
  }
  getParameters() {
    return structuredClone(this.parameters);
  }
  async setParameters(parameters: FakeSender['parameters']): Promise<void> {
    this.parameters = parameters;
  }
}

type Listener = (...values: unknown[]) => void;

export class FakeTransport {
  connectionState = 'new';
  closed = false;
  restarts = 0;
  /** Whether a restart finds a way to the server. */
  canRestart = true;
  readonly producers: { source: Source; id: string; track: MediaStreamTrack; closed: boolean; rtpSender: FakeSender }[] = [];
  readonly consumers: { id: string; producerId: string; track: MediaStreamTrack; closed: boolean }[] = [];
  readonly #listeners = new Map<string, Set<Listener>>();

  on(event: string, listener: Listener): void {
    this.#listeners.set(event, (this.#listeners.get(event) ?? new Set()).add(listener));
  }
  off(event: string, listener: Listener): void {
    this.#listeners.get(event)?.delete(listener);
  }
  become(state: string): void {
    this.connectionState = state;
    for (const listener of [...this.#listeners.get('connectionstatechange') ?? []]) {
      listener(state);
    }
  }
  #request(event: string, value: unknown): Promise<unknown> {
    return new Promise((resolve, reject) => {
      this.#listeners.get(event)?.forEach((listener) => listener(value, resolve, reject));
    });
  }
  async #connect(): Promise<void> {
    if (this.connectionState === 'new') {
      this.connectionState = 'connecting';
      await this.#request('connect', { dtlsParameters: {} });
      this.become('connected');
    }
  }
  async produce({ track, encodings, appData }: types.ProducerOptions) {
    await this.#connect();
    const { id } = await this.#request('produce', { rtpParameters: {}, appData }) as { id: string };
    const producer = {
      source: (appData as { source: Source }).source, id, track, closed: false,
      rtpSender: new FakeSender((encodings ?? []) as Record<string, unknown>[]),
      close() { producer.closed = true; },
      async replaceTrack(next: { track: MediaStreamTrack }) { producer.track = next.track; },
      getStats: async () => new Map(),
    };
    this.producers.push(producer as FakeTransport['producers'][number]);
    return producer;
  }
  async consume({ id, producerId, kind }: types.ConsumerOptions) {
    await this.#connect();
    const consumer = { id: id!, producerId: producerId!, track: fakeTrack(kind), closed: false, close() { consumer.closed = true; }, getStats: async () => new Map() };
    this.consumers.push(consumer);
    return consumer;
  }
  async restartIce(): Promise<void> {
    this.restarts += 1;
    if (this.canRestart) {
      this.become('connected');
    }
  }
  async getStats() {
    return new Map();
  }
  close(): void {
    this.closed = true;
  }
}

/** A call against a server that agrees to everything, unless told otherwise. */
export class FakeCall {
  readonly requests: MediaRequest[] = [];
  readonly states: CallMediaState[] = [];
  readonly refused: Source[] = [];
  readonly watchers: { source: Source; by: string[] }[] = [];
  readonly transports: { send: FakeTransport; receive: FakeTransport }[] = [];
  startOvers = 0;
  isSocketOpen = true;
  /** Return an error for a refusal, or null for no answer at all. */
  reply: (request: MediaRequest) => { data?: unknown; error?: string } | null = () => ({});
  readonly media: CallMedia;
  #published = 0;

  constructor() {
    this.media = new CallMedia({
      send: (id, request) => this.#receive(id, request),
      loadDevice: async () => this.#device(),
      startOver: () => { this.startOvers += 1; return this.isSocketOpen; },
      onStateChange: (state) => this.states.push(state),
      onTracksChange: () => {},
      onRefused: (source) => this.refused.push(source),
      onWatchers: (source, by) => this.watchers.push({ source, by }),
    });
  }

  get send(): FakeTransport {
    return this.transports.at(-1)!.send;
  }
  get receive(): FakeTransport {
    return this.transports.at(-1)!.receive;
  }
  asked(type: MediaRequest['type']): MediaRequest[] {
    return this.requests.filter((request) => request.type === type);
  }
  ready(tracks: Extract<MediaEvent, { event: 'ready' }>['tracks'] = []): void {
    this.media.handle({ event: 'ready', rtpCapabilities: {}, send: {}, receive: {}, tracks });
  }

  #receive(id: number, request: MediaRequest): boolean {
    if (!this.isSocketOpen) {
      return false;
    }
    this.requests.push(request);
    const reply = this.reply(request);
    if (reply) {
      const data = request.type === 'publish' ? { track: `own-${++this.#published}` } : reply.data;
      queueMicrotask(() => this.media.handle({ event: 'answer', id, data, ...(reply.error && { error: reply.error }) }));
    }
    return true;
  }

  #device(): Device {
    return fakeDevice(this.transports);
  }
}

/** @param transports gets the pair that is made on it. */
export function fakeDevice(transports: { send: FakeTransport; receive: FakeTransport }[]): Device {
  const made = { send: new FakeTransport(), receive: new FakeTransport() };
  const codecs = ['video/VP8', 'video/VP9', 'video/H264'].map((mimeType) => ({ mimeType, parameters: {} }));
  return {
    recvRtpCapabilities: {}, sendRtpCapabilities: { codecs }, load: async () => {},
    createSendTransport: () => { transports.push(made); return made.send; },
    createRecvTransport: () => made.receive,
  } as unknown as Device;
}

/** Somebody in a call who sends nothing. */
export function testParticipant(userId: string, overrides: Partial<ParticipantInfo> = {}): ParticipantInfo {
  return {
    identity: userId, userId, username: userId, isLocal: false, cachedUser: null,
    isMuted: false, isDeafened: false, isCameraOn: false, isScreenSharing: false,
    audioTrack: null, videoTrack: null, screenTrack: null, screenAudioTrack: null,
    ...overrides,
  };
}

export function speech(track = fakeTrack()): Outgoing {
  return { track, encodings: [{ maxBitrate: 48_000 }], sizes: [] };
}

export function picture(track = fakeTrack('video')): Outgoing {
  return {
    track, codec: 'vp8', sizes: [320, 640, 1280],
    encodings: [{ maxBitrate: 160_000 }, { maxBitrate: 600_000 }, { maxBitrate: 2_000_000 }],
  };
}
