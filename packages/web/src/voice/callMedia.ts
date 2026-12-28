import type { Device, types } from 'mediasoup-client';
import type { Direction, MediaEvent, MediaRequest, Source, Track } from '@veyvox/shared/src/protocol';
import { MediaRefusedError, MediaSignal, MediaUnansweredError } from './mediaSignal';

/**
 * Sound and pictures of one call: what this client sends, what it gets, and the two
 * connections that carry it. Knows nothing of React, stores or the screen.
 *
 * What should be sent and watched is kept apart from what is at the moment. Whenever
 * the server starts over (`ready`), everything that should be is set up again, and
 * nobody else has to know.
 */

export type CallMediaState =
  | 'starting'
  | 'connected'
  /** A connection broke; it is being repaired, and sound may still arrive over the other one. */
  | 'reconnecting'
  /** The media program does not run. The server says when it does again. */
  | 'unavailable'
  | 'closed';

export type OutgoingCodec = 'vp8' | 'vp9' | 'h264';

/** One of the pictures (or the one sound) sent at once. */
export interface OutgoingEncoding {
  maxBitrate: number;
  maxFramerate?: number;
  scaleResolutionDownBy?: number;
}

export interface Outgoing {
  track: MediaStreamTrack;
  /** Smallest first. */
  encodings: OutgoingEncoding[];
  /** Longer side of each picture, in the same order. Empty for sound. */
  sizes: number[];
  /** Only for pictures. */
  codec?: OutgoingCodec;
  codecOptions?: types.ProducerCodecOptions;
  degradationPreference?: RTCDegradationPreference;
}

export type OutgoingQuality = Pick<Outgoing, 'encodings' | 'degradationPreference'>;

export interface RemoteTrack extends Track {
  /** Null until it arrives, and while it is not watched. */
  media: MediaStreamTrack | null;
}

export interface StatSource {
  direction: Direction;
  source: Source;
  /** Whose; null for what this client sends. */
  userId: string | null;
  media: MediaStreamTrack | null;
  getStats: () => Promise<RTCStatsReport>;
}

export interface CallMediaOptions {
  /** Hands a request to the socket; false if there is none at the moment. */
  send: (id: number, request: MediaRequest) => boolean;
  loadDevice: (routerRtpCapabilities: types.RtpCapabilities) => Promise<Device>;
  /** Asks the server for a new start: its answer is another `ready`. False if it cannot be asked now. */
  startOver: () => boolean;
  onStateChange: (state: CallMediaState) => void;
  /** What others send, or what arrives of it, changed. */
  onTracksChange: () => void;
  /** The server does not take something any more, for example because it is not allowed now. */
  onRefused: (source: Source) => void;
  /** Who watches what this client sends. */
  onWatchers: (source: Source, userIds: string[]) => void;
}

/** A short gap is over by itself; repairing it at once would only add another one. */
const DISCONNECTED_GRACE_MS = 1_000;
/** How long a repaired connection may take before the next attempt. */
const RESTART_TIMEOUT_MS = 4_000;
const RESTART_ATTEMPTS = 4;
const START_OVER_DELAYS_MS = [0, 2_000, 5_000, 10_000, 30_000] as const;
/** How long a picture nobody wants any more is still sent. Somebody resizing a window must not stop and start encoders. */
const UNWANTED_GRACE_MS = 3_000;
/** A muted microphone sends nothing after this long. Before that it sends silence, so that talking again starts at once. */
const SILENT_AFTER_MS = 2_000;
const WATCH_RETRY_MS = 2_000;
const WATCH_ATTEMPTS = 3;
const NOBODY = -1;

/** Everything of one `ready`. */
interface Link {
  device: Device;
  send: types.Transport;
  receive: types.Transport;
  /** The server knows what this client can play. */
  isListening: boolean;
  producers: Map<Source, types.Producer>;
  consumers: Map<string, types.Consumer>;
  /** Track → the size the server was asked for. */
  watching: Map<string, number>;
  /** The largest picture somebody wants, and the largest that is sent. */
  wanted: Map<Source, number>;
  sent: Map<Source, number>;
  /** Directions whose connection worked and does not now. */
  lost: Set<Direction>;
  repairing: Set<Direction>;
  timers: Set<ReturnType<typeof setTimeout>>;
  /** Consumers are made one after another, in the order the server made them. */
  receiving: Promise<void>;
}

const videoKey = (userId: string, source: Source): string => `${source}:${userId}`;

function isPicture(source: Source): boolean {
  return source === 'camera' || source === 'screen';
}

/** Sound and picture that belong together are played together: lips, and films on a shared screen. */
function streamOf({ userId, source }: Track): string {
  return source === 'screen' || source === 'screen_audio' ? `${userId}-screen` : userId;
}

export class CallMedia {
  readonly #signal: MediaSignal;
  #state: CallMediaState = 'starting';
  #link: Link | null = null;
  /** Counts `ready`s, so that a slow start does not finish after a newer one. */
  #generation = 0;
  #startOverAttempts = 0;
  #startOverTimer: ReturnType<typeof setTimeout> | undefined;
  readonly #outgoing = new Map<Source, Outgoing>();
  /** Per source, so that two changes to one thing never overlap. */
  readonly #turns = new Map<Source, Promise<void>>();
  readonly #remote = new Map<string, RemoteTrack>();
  /** `videoKey` → how large it is drawn. */
  readonly #watched = new Map<string, number>();
  #isMuted = false;
  #isSilent = false;
  #silentTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly options: CallMediaOptions) {
    this.#signal = new MediaSignal(options.send);
  }

  get state(): CallMediaState {
    return this.#state;
  }

  /** What others send. */
  get remoteTracks(): RemoteTrack[] {
    return [...this.#remote.values()];
  }

  /** The capture this client sends as `source`, whether or not it goes out at this moment. */
  sending(source: Source): MediaStreamTrack | null {
    return this.#outgoing.get(source)?.track ?? null;
  }

  handle(event: MediaEvent): void {
    if (this.#state === 'closed') {
      return;
    }
    switch (event.event) {
      case 'ready':
        void this.#start(event);
        break;
      case 'answer':
        this.#signal.answer(event);
        break;
      case 'track_added':
        this.#remote.set(event.track, { track: event.track, userId: event.userId, source: event.source, media: null });
        this.options.onTracksChange();
        this.#updateWatch(event.track);
        break;
      case 'track_removed':
        this.#removeTrack(event.track);
        break;
      case 'receiving':
        this.#receive(event);
        break;
      case 'wanted':
        this.#setWanted(event.source, event.size ?? NOBODY);
        break;
      case 'watched':
        this.options.onWatchers(event.source, event.by);
        break;
      case 'unavailable':
        this.#generation += 1;
        clearTimeout(this.#startOverTimer);
        this.#dropLink();
        this.options.onTracksChange();
        this.#setState('unavailable');
        break;
    }
  }

  /**
   * Sends a track from now on, instead of what was sent as `source` before. It belongs
   * to this call from here: it is stopped when something replaces it or the call ends.
   * Resolves once it is sent, or at once while there is no connection. If it rejects the
   * track is the caller's again.
   */
  async publish(source: Source, outgoing: Outgoing): Promise<void> {
    if (this.#state === 'closed') {
      // The call was left while the device opened. Nobody else would switch it off.
      outgoing.track.stop();
      return;
    }
    const before = this.#outgoing.get(source);
    if (before && before.track !== outgoing.track) {
      before.track.stop();
    }
    this.#outgoing.set(source, outgoing);
    this.#followMute();
    this.options.onTracksChange();
    const link = this.#link;
    if (!link?.isListening) {
      return;
    }
    try {
      await this.#produce(link, source);
    } catch (error) {
      if (error instanceof MediaUnansweredError && this.#outgoing.get(source) === outgoing) {
        // The connection broke meanwhile. It goes out with the next one.
        this.#startOverIfCurrent(link);
        return;
      }
      if (this.#outgoing.get(source) === outgoing) {
        this.#outgoing.delete(source);
        this.options.onTracksChange();
      }
      throw error;
    }
  }

  /** Goes on with another track, without a new connection and without anybody noticing. */
  async replaceTrack(source: Source, track: MediaStreamTrack): Promise<void> {
    const outgoing = this.#outgoing.get(source);
    if (!outgoing) {
      throw new Error(`Nothing is sent as ${source}`);
    }
    const before = outgoing.track;
    outgoing.track = track;
    this.#followMute();
    await this.#inTurn(source, async () => {
      await this.#link?.producers.get(source)?.replaceTrack({ track: outgoing.track });
    });
    if (before !== track) {
      before.stop();
    }
    this.options.onTracksChange();
  }

  /** Changes how good something is while it is sent. */
  async setQuality(source: Source, quality: OutgoingQuality): Promise<void> {
    const outgoing = this.#outgoing.get(source);
    if (!outgoing) {
      return;
    }
    outgoing.encodings = quality.encodings;
    outgoing.degradationPreference = quality.degradationPreference;
    await this.#inTurn(source, async () => {
      if (this.#link) {
        await this.#tune(this.#link, source);
      }
    });
  }

  /** @param keepTrack whether the capture goes on, for its owner to use again. */
  async unpublish(source: Source, { keepTrack = false } = {}): Promise<void> {
    const outgoing = this.#outgoing.get(source);
    if (!outgoing) {
      return;
    }
    this.#outgoing.delete(source);
    if (!keepTrack) {
      outgoing.track.stop();
    }
    this.options.onTracksChange();
    await this.#inTurn(source, async () => {
      const link = this.#link;
      const producer = link?.producers.get(source);
      if (!link || !producer) {
        return;
      }
      link.producers.delete(source);
      producer.close();
      try {
        await this.#signal.ask({ type: 'unpublish', source });
      } catch (error) {
        // Others would go on seeing its last picture.
        if (error instanceof MediaUnansweredError) {
          this.#startOverIfCurrent(link);
        }
      }
    });
  }

  /**
   * Silences the microphone here, before anything leaves this computer. It needs no
   * server, so it works while the connection to it is away.
   */
  setMuted(isMuted: boolean): void {
    this.#isMuted = isMuted;
    this.#followMute();
    clearTimeout(this.#silentTimer);
    if (isMuted) {
      this.#silentTimer = setTimeout(() => this.#setSilent(true), SILENT_AFTER_MS);
    } else {
      this.#setSilent(false);
    }
  }

  /**
   * Asks for something somebody sends, now or once they send it.
   * @param size how large it is drawn, in device pixels on the longer side; null for not at all.
   */
  watch(userId: string, source: Source, size: number | null): void {
    const key = videoKey(userId, source);
    if ((this.#watched.get(key) ?? null) === size) {
      return;
    }
    if (size === null) {
      this.#watched.delete(key);
    } else {
      this.#watched.set(key, size);
    }
    for (const track of this.#remote.values()) {
      if (videoKey(track.userId, track.source) === key) {
        this.#updateWatch(track.track);
      }
    }
  }

  /** This device is on another network now: its old addresses may lead nowhere. */
  networkChanged(): void {
    const link = this.#link;
    if (!link) {
      return;
    }
    for (const direction of ['send', 'receive'] as const) {
      if (link[direction].connectionState !== 'new') {
        void this.#repair(link, direction);
      }
    }
  }

  statSources(): StatSource[] {
    const link = this.#link;
    if (!link) {
      return [];
    }
    const sent = [...link.producers].map(([source, producer]): StatSource => ({
      direction: 'send', source, userId: null, media: producer.track, getStats: () => producer.getStats(),
    }));
    const received = [...link.consumers].flatMap(([id, consumer]): StatSource[] => {
      const track = this.#remote.get(id);
      return track
        ? [{ direction: 'receive', source: track.source, userId: track.userId, media: consumer.track, getStats: () => consumer.getStats() }]
        : [];
    });
    return [...sent, ...received];
  }

  /** Statistics of each connection that is in use. */
  async connectionStats(): Promise<{ direction: Direction; stats: RTCStatsReport }[]> {
    const link = this.#link;
    if (!link) {
      return [];
    }
    const used = (['send', 'receive'] as const).filter((direction) => link[direction].connectionState !== 'new');
    const read = await Promise.all(used.map(async (direction) => {
      try {
        return [{ direction, stats: await link[direction].getStats() }];
      } catch {
        // Closed under it by a new start; the next read finds the new one.
        return [];
      }
    }));
    return read.flat();
  }

  /** Ends everything, the captures included. */
  close(): void {
    if (this.#state === 'closed') {
      return;
    }
    this.#generation += 1;
    clearTimeout(this.#startOverTimer);
    clearTimeout(this.#silentTimer);
    this.#dropLink();
    for (const { track } of this.#outgoing.values()) {
      track.stop();
    }
    this.#outgoing.clear();
    this.#watched.clear();
    this.#setState('closed');
  }

  async #start(ready: Extract<MediaEvent, { event: 'ready' }>): Promise<void> {
    const generation = ++this.#generation;
    const isCurrent = () => generation === this.#generation;
    const isFirst = this.#state === 'starting';
    clearTimeout(this.#startOverTimer);
    this.#dropLink();
    if (!isFirst) {
      this.#setState('reconnecting');
    }
    for (const track of ready.tracks) {
      this.#remote.set(track.track, { ...track, media: null });
    }

    try {
      const device = await this.options.loadDevice(ready.rtpCapabilities as types.RtpCapabilities);
      if (!isCurrent()) {
        return;
      }
      const link = this.#openLink(device, ready);
      this.#link = link;
      await this.#signal.ask({ type: 'listen', rtpCapabilities: device.recvRtpCapabilities });
      if (!isCurrent()) {
        return;
      }
      link.isListening = true;
      this.#startOverAttempts = 0;
      this.#updateState();
      this.options.onTracksChange();
      for (const track of this.#remote.keys()) {
        this.#updateWatch(track);
      }
      for (const source of this.#outgoing.keys()) {
        void this.#publishAgain(link, source);
      }
    } catch (error) {
      if (isCurrent()) {
        console.warn('[voice] The media connection could not start:', error);
        this.#startOver();
      }
    }
  }

  #openLink(device: Device, ready: Extract<MediaEvent, { event: 'ready' }>): Link {
    const link: Link = {
      device,
      send: device.createSendTransport(ready.send as types.TransportOptions),
      receive: device.createRecvTransport(ready.receive as types.TransportOptions),
      isListening: false,
      producers: new Map(),
      consumers: new Map(),
      watching: new Map(),
      wanted: new Map(),
      sent: new Map(),
      lost: new Set(),
      repairing: new Set(),
      timers: new Set(),
      receiving: Promise.resolve(),
    };
    for (const direction of ['send', 'receive'] as const) {
      link[direction].on('connect', ({ dtlsParameters }, resolve, reject) => {
        this.#signal.ask({ type: 'connect', direction, dtlsParameters }).then(() => resolve(), reject);
      });
      link[direction].on('connectionstatechange', (state) => this.#connectionChanged(link, direction, state));
    }
    link.send.on('produce', ({ rtpParameters, appData }, resolve, reject) => {
      const { source, sizes } = appData as { source: Source; sizes: number[] };
      this.#signal.ask({ type: 'publish', source, rtpParameters, sizes })
        .then((data) => resolve({ id: (data as { track: string }).track }), reject);
    });
    return link;
  }

  #dropLink(): void {
    const link = this.#link;
    this.#link = null;
    this.#signal.reset();
    this.#remote.clear();
    if (link) {
      link.timers.forEach(clearTimeout);
      link.send.close();
      link.receive.close();
    }
  }

  #setState(state: CallMediaState): void {
    if (this.#state === state) {
      return;
    }
    this.#state = state;
    this.options.onStateChange(state);
  }

  #updateState(): void {
    if (this.#link?.isListening) {
      this.#setState(this.#link.lost.size === 0 ? 'connected' : 'reconnecting');
    }
  }

  #startOverIfCurrent(link: Link | null): void {
    if (link && link === this.#link) {
      this.#startOver();
    }
  }

  /** For when a connection cannot be repaired. */
  #startOver(): void {
    const delay = START_OVER_DELAYS_MS[Math.min(this.#startOverAttempts, START_OVER_DELAYS_MS.length - 1)]!;
    this.#startOverAttempts += 1;
    this.#setState('reconnecting');
    clearTimeout(this.#startOverTimer);
    this.#startOverTimer = setTimeout(() => {
      // Its answer is a `ready`, which stops this timer. Without one it asks again.
      this.options.startOver();
      this.#startOver();
    }, delay);
  }

  // --- Connections ---

  #connectionChanged(link: Link, direction: Direction, state: types.ConnectionState): void {
    if (link !== this.#link) {
      return;
    }
    if (state === 'connected') {
      link.lost.delete(direction);
      this.#updateState();
    } else if (state === 'disconnected' || state === 'failed') {
      link.lost.add(direction);
      this.#updateState();
      this.#later(link, state === 'failed' ? 0 : DISCONNECTED_GRACE_MS, () => {
        if (link.lost.has(direction)) {
          void this.#repair(link, direction);
        }
      });
    }
  }

  /** Finds a new way to the server for a connection. Everything on it goes on where it was. */
  async #repair(link: Link, direction: Direction): Promise<void> {
    if (link.repairing.has(direction)) {
      return;
    }
    link.repairing.add(direction);
    try {
      for (let attempt = 0; attempt < RESTART_ATTEMPTS && link === this.#link; attempt += 1) {
        try {
          const iceParameters = await this.#signal.ask({ type: 'restart', direction }) as types.IceParameters;
          await link[direction].restartIce({ iceParameters });
          if (await this.#isBack(link, direction)) {
            return;
          }
        } catch (error) {
          if (link === this.#link) {
            console.warn(`[voice] Could not repair the ${direction} connection:`, error);
          }
        }
      }
      if (link === this.#link) {
        this.#startOver();
      }
    } finally {
      link.repairing.delete(direction);
    }
  }

  #isBack(link: Link, direction: Direction): Promise<boolean> {
    return new Promise((resolve) => {
      const transport = link[direction];
      const done = (isBack: boolean) => {
        clearTimeout(timer);
        transport.off('connectionstatechange', check);
        resolve(isBack);
      };
      const check = () => {
        if (link !== this.#link || transport.connectionState === 'connected') {
          done(true);
        }
      };
      const timer = setTimeout(() => done(false), RESTART_TIMEOUT_MS);
      transport.on('connectionstatechange', check);
      check();
    });
  }

  #later(link: Link, delay: number, run: () => void): void {
    const timer = setTimeout(() => {
      link.timers.delete(timer);
      if (link === this.#link) {
        run();
      }
    }, delay);
    link.timers.add(timer);
  }

  // --- Sending ---

  #inTurn(source: Source, run: () => Promise<void>): Promise<void> {
    const turn = (this.#turns.get(source) ?? Promise.resolve()).catch(() => {}).then(run);
    this.#turns.set(source, turn);
    return turn;
  }

  async #publishAgain(link: Link, source: Source): Promise<void> {
    try {
      await this.#produce(link, source);
    } catch (error) {
      if (link !== this.#link || !this.#outgoing.has(source)) {
        return;
      }
      console.warn(`[voice] Could not send the ${source} again:`, error);
      if (error instanceof MediaRefusedError) {
        this.#giveUp(source);
      } else {
        this.#startOver();
      }
    }
  }

  #produce(link: Link, source: Source): Promise<void> {
    return this.#inTurn(source, async () => {
      const outgoing = this.#outgoing.get(source);
      if (!outgoing || link !== this.#link) {
        return;
      }
      link.producers.get(source)?.close();
      link.producers.delete(source);
      link.wanted.delete(source);

      const { track, encodings, sizes, codec, codecOptions } = outgoing;
      const producer = await link.send.produce({
        track,
        encodings: encodings.map((encoding) => ({ ...encoding })),
        ...(codec && { codec: this.#codecOf(link, codec) }),
        ...(codecOptions && { codecOptions }),
        // Captures are stopped, and the microphone silenced, only by whoever owns them.
        stopTracks: false,
        disableTrackOnPause: false,
        appData: { source, sizes },
      });
      if (link !== this.#link) {
        return;
      }
      link.producers.set(source, producer);
      link.sent.set(source, encodings.length - 1);
      if (outgoing.track !== track) {
        await producer.replaceTrack({ track: outgoing.track });
      }
      await this.#tune(link, source);
      // The server may have said that nobody looks before it said that it has it.
      this.#applyWanted(link, source);
    });
  }

  /** H.264 comes in profiles. The best one is listed only where the video engine does it, and is preferred. */
  #codecOf(link: Link, codec: OutgoingCodec): types.RtpCodecCapability {
    const found = (link.device.sendRtpCapabilities.codecs ?? [])
      .filter(({ mimeType }) => mimeType.toLowerCase() === `video/${codec}`);
    const best = found.find(({ parameters }) => /^64/.test(String(parameters?.['profile-level-id'] ?? ''))) ?? found[0];
    if (!best) {
      throw new Error(`This browser and the server have no ${codec} in common`);
    }
    return best;
  }

  /** Brings what the encoder does in line with what it should do. No new negotiation, no new picture. */
  async #tune(link: Link, source: Source): Promise<void> {
    const outgoing = this.#outgoing.get(source);
    const sender = link.producers.get(source)?.rtpSender;
    if (!outgoing || !sender) {
      return;
    }
    const largest = source === 'microphone' && this.#isSilent ? NOBODY : link.sent.get(source) ?? NOBODY;
    // Speech is sent before everything else when there is not room for all of it.
    const priority: RTCPriorityType = source === 'microphone' ? 'high' : 'low';
    const parameters = sender.getParameters();
    if (!parameters.encodings?.length) {
      return;
    }
    parameters.encodings.forEach((encoding, index) => {
      Object.assign(encoding, outgoing.encodings[index], { active: index <= largest, priority, networkPriority: priority });
    });
    if (outgoing.degradationPreference) {
      parameters.degradationPreference = outgoing.degradationPreference;
    }
    try {
      await sender.setParameters(parameters);
    } catch (error) {
      // It goes on as it was, which is no reason to end it.
      console.warn(`[voice] The encoder of the ${source} did not take its settings:`, error);
    }
  }

  #setWanted(source: Source, size: number): void {
    const link = this.#link;
    if (!link) {
      return;
    }
    link.wanted.set(source, size);
    this.#applyWanted(link, source);
  }

  /** More at once, less only after a while. */
  #applyWanted(link: Link, source: Source): void {
    const apply = () => {
      const wanted = link.wanted.get(source);
      if (wanted === undefined || wanted === link.sent.get(source) || !link.producers.has(source)) {
        return;
      }
      link.sent.set(source, wanted);
      void this.#inTurn(source, () => this.#tune(link, source));
    };
    if ((link.wanted.get(source) ?? NOBODY) > (link.sent.get(source) ?? NOBODY)) {
      apply();
    } else {
      this.#later(link, UNWANTED_GRACE_MS, apply);
    }
  }

  #followMute(): void {
    const microphone = this.#outgoing.get('microphone');
    if (microphone) {
      microphone.track.enabled = !this.#isMuted;
    }
  }

  #setSilent(isSilent: boolean): void {
    if (this.#isSilent === isSilent) {
      return;
    }
    this.#isSilent = isSilent;
    void this.#inTurn('microphone', async () => {
      if (this.#link) {
        await this.#tune(this.#link, 'microphone');
      }
    });
  }

  #giveUp(source: Source): void {
    this.#outgoing.get(source)?.track.stop();
    this.#outgoing.delete(source);
    this.options.onTracksChange();
    this.options.onRefused(source);
  }

  // --- Receiving ---

  #removeTrack(id: string): void {
    const link = this.#link;
    const own = [...link?.producers ?? []].find(([, producer]) => producer.id === id);
    if (link && own) {
      const [source, producer] = own;
      link.producers.delete(source);
      producer.close();
      this.#giveUp(source);
      return;
    }
    if (!this.#remote.delete(id)) {
      return;
    }
    link?.consumers.get(id)?.close();
    link?.consumers.delete(id);
    link?.watching.delete(id);
    this.options.onTracksChange();
  }

  /** Asks the server for a track, for another size of it, or not to send it any more. */
  #updateWatch(id: string, attempt = 1): void {
    const link = this.#link;
    const track = this.#remote.get(id);
    if (!link?.isListening || !track || track.source === 'microphone') {
      return;
    }
    const size = this.#watched.get(videoKey(track.userId, track.source)) ?? null;
    const asked = link.watching.get(id) ?? null;
    if (size === asked) {
      return;
    }

    if (size === null) {
      link.watching.delete(id);
      link.consumers.get(id)?.close();
      link.consumers.delete(id);
      track.media = null;
      this.options.onTracksChange();
      this.#signal.ask({ type: 'unwatch', track: id }).catch(() => {});
      return;
    }
    link.watching.set(id, size);
    this.#signal.ask({ type: 'watch', track: id, size }).catch((error: unknown) => {
      if (link !== this.#link || link.watching.get(id) !== size) {
        return;
      }
      console.warn(`[voice] Could not watch the ${track.source} of somebody:`, error);
      if (asked === null) {
        link.watching.delete(id);
      } else {
        link.watching.set(id, asked);
      }
      if (attempt < WATCH_ATTEMPTS) {
        this.#later(link, WATCH_RETRY_MS, () => this.#updateWatch(id, attempt + 1));
      }
    });
  }

  #receive({ track: id, id: consumerId, rtpParameters }: Extract<MediaEvent, { event: 'receiving' }>): void {
    const link = this.#link;
    if (!link) {
      return;
    }
    link.receiving = link.receiving.then(async () => {
      const track = this.#remote.get(id);
      const isExpected = () => link === this.#link && track !== undefined && this.#remote.get(id) === track
        && (track.source === 'microphone' || link.watching.has(id));
      if (!track || !isExpected()) {
        return;
      }
      link.consumers.get(id)?.close();
      const consumer = await link.receive.consume({
        id: consumerId,
        producerId: id,
        kind: isPicture(track.source) ? 'video' : 'audio',
        rtpParameters: rtpParameters as types.RtpParameters,
        streamId: streamOf(track),
      });
      if (!isExpected()) {
        consumer.close();
        return;
      }
      link.consumers.set(id, consumer);
      track.media = consumer.track;
      this.options.onTracksChange();
      if (isPicture(track.source)) {
        // Not awaited: the next one must not wait for this answer.
        this.#signal.ask({ type: 'drawing', track: id }).catch((error: unknown) => {
          console.warn('[voice] A picture did not start:', error);
        });
      }
    }).catch((error: unknown) => {
      console.warn('[voice] Something sent to this client cannot be played:', error);
      if (error instanceof MediaUnansweredError) {
        this.#startOverIfCurrent(link);
      }
    });
  }
}
