import { RnnoiseWorkletNode, loadRnnoise } from '@sapphi-red/web-noise-suppressor';
import rnnoiseWorkletPath from './rnnoise.worklet.ts?worker&url';
import rnnoiseWasmPath from '@sapphi-red/web-noise-suppressor/rnnoise.wasm?url';
import rnnoiseWasmSimdPath from '@sapphi-red/web-noise-suppressor/rnnoise_simd.wasm?url';
import voiceGateWorkletPath from './voiceGate.worklet.ts?worker&url';
import {
  resolveVoiceGateConfig,
  VOICE_GATE_DEFAULT_THRESHOLD_DB,
  VOICE_GATE_PROCESSOR_NAME,
  VOICE_LEVEL_FLOOR_DB,
  type VoiceGateConfig,
  type VoiceGateConfigMessage,
  type VoiceGateReport,
} from './voiceGate';

/** Live level of the local microphone, as measured by the voice gate. */
export interface VoiceLevel {
  /** Loudest level over the last report interval, in dBFS. */
  levelDb: number;
  /** Whether voice is detected (the gate is open, or would be). */
  active: boolean;
}

const IDLE_SUSPEND_MS = 1_500;
const RESUME_TIMEOUT_MS = 1_000;
/**
 * Output buffering, in seconds. The browser default ("interactive") is a single
 * 10 ms quantum: when a game or a screen-share encoder holds the CPU for longer
 * than that, every voice crackles at once. 30 ms rides those stalls out and is
 * still far below what a conversation notices.
 */
const OUTPUT_LATENCY_SECONDS = 0.03;
/** Resume attempts after the system suspends the context in the middle of a call. */
const VOICE_RESUME_DELAYS_MS = [250, 1_000, 3_000, 10_000, 30_000] as const;

export class AudioManager {
  private static instance: AudioManager | null = null;
  private ctx: AudioContext | null = null;
  private inputGain: GainNode | null = null;
  private inputSource: MediaStreamAudioSourceNode | null = null;
  private inputDestination: MediaStreamAudioDestinationNode | null = null;
  private silentGain: GainNode | null = null;
  private analyser: AnalyserNode | null = null;
  private masterCompressor: DynamicsCompressorNode | null = null;
  private masterBoost: GainNode | null = null;
  
  private currentInputDeviceId: string = 'default';
  private desiredOutputDeviceId: string = 'default';
  private desiredInputVolume = 100;
  private currentStream: MediaStream | null = null;
  private isInitialized = false;
  
  private listeners: Set<() => void> = new Set();
  private soundBuffers: Map<string, AudioBuffer> = new Map();
  private voiceEchoCancellation = true;
  private voiceNoiseSuppression = true;
  private voiceAutoGainControl = true;
  private streamGeneration = 0;
  // Separate from streamGeneration: only leaving capture invalidates pending work.
  private inputReleaseGeneration = 0;
  private inputSwitchChain: Promise<MediaStream | null> = Promise.resolve(null);
  private rnnoiseNode: AudioWorkletNode | null = null;
  private stereoMerger: ChannelMergerNode | null = null;
  private rnnoiseEnabled = false;
  private rnnoiseReady = false;
  private keepAlive: { oscillator: OscillatorNode; gain: GainNode } | null = null;
  private readonly voiceSessions = new Set<symbol>();
  private readonly playbacks = new Set<symbol>();
  private idleTimer?: ReturnType<typeof setTimeout>;
  private voiceResumeTimer?: ReturnType<typeof setTimeout>;
  private suspending: Promise<void> | null = null;
  private resuming: Promise<void> | null = null;
  private interruptedInVoice = false;
  private releasePendingInput: (() => void) | null = null;

  // Voice gate (voiceGate.worklet.ts): sits between inputGain and
  // inputDestination once loaded. Until then, and if loading fails, inputGain
  // feeds inputDestination directly and `getVoiceLevel()` returns null.
  private voiceGateNode: AudioWorkletNode | null = null;
  private voiceGateLoading: Promise<void> | null = null;
  private voiceGateConfig: VoiceGateConfig = resolveVoiceGateConfig({
    enabled: false,
    thresholdDb: VOICE_GATE_DEFAULT_THRESHOLD_DB,
    pushToTalk: false,
  });
  private voiceLevel: VoiceLevel = { levelDb: VOICE_LEVEL_FLOOR_DB, active: false };
  private voiceLevelListeners: Set<(level: VoiceLevel) => void> = new Set();

  // Cached `getUserMedia` denial. After a NotAllowedError, subsequent
  // `setInputDevice` calls (e.g. `useLiveKit.syncMic` racing the user's
  // tap on a denial prompt) re-throw the cached error WITHOUT issuing a
  // second `getUserMedia` — iOS Safari otherwise queues a second permission
  // prompt that has lost its user-gesture activation, which on iOS PWA
  // standalone leads to a permanently hung silent prompt. The cache is
  // cleared by `clearInputDenial()` (called from the user-gesture-driven
  // `requestMicPermission` retry path in `utils/voice.ts`) so a fresh user
  // gesture can re-attempt cleanly.
  private inputDenialError: Error | null = null;

  // Subscribers notified when the *upstream* getUserMedia track ends unexpectedly
  // (hardware unplug, OS-level revoke, system audio service crash). Distinct from
  // the published mic track's `onended` — the published track is a clone of the
  // WebAudio destination node, which never ends on upstream loss.
  private inputTrackEndedListeners: Set<(reason: 'unplug' | 'revoke' | 'unknown') => void> = new Set();
  private inputTrackChangedListeners: Set<() => void> = new Set();

  private constructor() {}

  static getInstance(): AudioManager {
    if (!AudioManager.instance) {
      AudioManager.instance = new AudioManager();
    }
    return AudioManager.instance;
  }

  private initContext() {
    if (this.ctx) return;
    const AudioContextClass = window.AudioContext || (window as any).webkitAudioContext;
    this.ctx = new AudioContextClass({ sampleRate: 48000, latencyHint: OUTPUT_LATENCY_SECONDS });
    
    this.inputGain = this.ctx.createGain();
    this.inputDestination = this.ctx.createMediaStreamDestination();
    this.analyser = this.ctx.createAnalyser();
    this.analyser.fftSize = 256;
    
    this.silentGain = this.ctx.createGain();
    this.silentGain.gain.value = 0;

    // Master compressor/limiter — prevents clipping when multiple
    // audio sources (voice + stream) sum at the output.
    this.masterCompressor = this.ctx.createDynamicsCompressor();
    this.masterCompressor.threshold.value = -1;    // only engage near digital clipping
    this.masterCompressor.knee.value = 0.5;        // hard knee — transparent below threshold
    this.masterCompressor.ratio.value = 4;         // gentle limiting, no ducking
    this.masterCompressor.attack.value = 0.0005;   // 0.5ms — catch transient peaks
    this.masterCompressor.release.value = 0.01;    // 10ms — recover quickly
    // +3dB boost before the limiter — drives a hotter signal into the
    // compressor, raising perceived loudness while peaks are still caught.
    this.masterBoost = this.ctx.createGain();
    this.masterBoost.gain.value = 1.41; // +3dB
    this.masterBoost.connect(this.masterCompressor);
    this.masterCompressor.connect(this.ctx.destination);

    this.inputGain.connect(this.inputDestination);
    this.inputGain.connect(this.analyser);
    this.inputGain.connect(this.silentGain);
    this.silentGain.connect(this.ctx.destination);

    this.inputGain.gain.setValueAtTime(this.desiredInputVolume / 100, this.ctx.currentTime);
    this.syncVoiceKeepAlive();

    this.loadVoiceGate();

    this.ctx.onstatechange = () => {
      console.log(`[AudioManager] Context state: ${this.ctx?.state}`);
      if (this.ctx?.state === 'running') {
        this.cancelVoiceResume();
        this.notifyResumed();
        this.scheduleIdleSuspend();
        return;
      }
      // A stopped context stops the gate's reports; drop the last one so
      // nothing keeps reading "speaking" from it.
      this.publishVoiceLevel({ levelDb: VOICE_LEVEL_FLOOR_DB, active: false });
      if (String(this.ctx?.state) === 'interrupted' && this.hasVoiceSession()) {
        this.interruptedInVoice = true;
      } else if (this.ctx?.state === 'suspended') {
        this.scheduleVoiceResume();
      }
    };

    this.isInitialized = true;

    // Apply pending output device selection (user preference loaded before context creation)
    this.applyOutputDevice();
    this.scheduleIdleSuspend();
  }

  private syncVoiceKeepAlive(): void {
    const ctx = this.ctx;
    if (!ctx) return;
    if (this.hasVoiceSession()) {
      if (this.keepAlive) return;
      // Safari may stop a silent WebRTC graph. Keep it ticking only for voice,
      // never for idle UI or one-shot playback.
      const oscillator = ctx.createOscillator();
      oscillator.frequency.value = 20;
      const gain = ctx.createGain();
      gain.gain.value = 0.00001;
      oscillator.connect(gain);
      gain.connect(ctx.destination);
      oscillator.start();
      this.keepAlive = { oscillator, gain };
    } else if (this.keepAlive) {
      const { oscillator, gain } = this.keepAlive;
      this.keepAlive = null;
      oscillator.stop();
      oscillator.disconnect();
      gain.disconnect();
    }
  }

  private hasAudioActivity(): boolean {
    return this.hasVoiceSession() || this.playbacks.size > 0 || this.hasActiveStream();
  }

  private cancelIdleSuspend(): void {
    clearTimeout(this.idleTimer);
    this.idleTimer = undefined;
  }

  private scheduleIdleSuspend(): void {
    const ctx = this.ctx;
    if (this.idleTimer !== undefined || ctx?.state !== 'running' || this.hasAudioActivity()) return;
    this.idleTimer = setTimeout(() => {
      this.idleTimer = undefined;
      if (ctx.state !== 'running' || this.hasAudioActivity()) return;
      const pending = ctx.suspend().catch((error: unknown) => {
        console.error('[AudioManager] Failed to suspend idle context:', error);
      });
      this.suspending = pending;
      void pending.then(() => { if (this.suspending === pending) this.suspending = null; });
    }, IDLE_SUSPEND_MS);
  }

  private cancelVoiceResume(): void {
    clearTimeout(this.voiceResumeTimer);
    this.voiceResumeTimer = undefined;
  }

  /**
   * The system can suspend a running context (an audio device lost or reset, a
   * renderer starved of CPU). The gesture handlers in AppLayout would bring it
   * back, but a fullscreen game receives those gestures instead, so the whole
   * call would stay silent. Only follows a real `suspended` transition: a
   * context still waiting for its first gesture never reports one.
   */
  private scheduleVoiceResume(attempt = 0): void {
    if (this.voiceResumeTimer !== undefined || attempt >= VOICE_RESUME_DELAYS_MS.length || !this.hasVoiceSession()) return;
    this.voiceResumeTimer = setTimeout(() => {
      this.voiceResumeTimer = undefined;
      if (this.ctx?.state !== 'suspended' || !this.hasVoiceSession()) return;
      void this.resumeContext().then(() => {
        if (this.ctx?.state === 'suspended') this.scheduleVoiceResume(attempt + 1);
      });
    }, VOICE_RESUME_DELAYS_MS[attempt]);
  }

  private holdAudio(set: Set<symbol>): () => void {
    const lease = Symbol();
    set.add(lease);
    this.cancelIdleSuspend();
    if (set === this.voiceSessions) this.syncVoiceKeepAlive();
    return () => {
      if (!set.delete(lease)) return;
      if (set === this.voiceSessions) {
        this.syncVoiceKeepAlive();
        if (!this.hasVoiceSession()) {
          this.interruptedInVoice = false;
          this.cancelVoiceResume();
        }
      }
      this.scheduleIdleSuspend();
    };
  }

  acquireAudioSession(): () => void {
    return this.holdAudio(this.voiceSessions);
  }

  /** Includes a connection attempt waiting for AudioContext.resume(). */
  hasVoiceSession(): boolean {
    return this.voiceSessions.size > 0;
  }

  /** A sound owner holds this from the beginning of a start through stop/end. */
  acquirePlayback(): () => void {
    return this.holdAudio(this.playbacks);
  }

  /** An unrelated gesture must not wake idle audio; an actual blocked sound can. */
  resumeIfInUse(): void {
    if (this.ctx && this.ctx.state !== 'closed' && this.hasAudioActivity()
      && (this.ctx.state !== 'running' || this.suspending || this.interruptedInVoice)) {
      void this.resumeContext();
    }
  }

  /**
   * Routes all Web Audio output to the specified device via AudioContext.setSinkId().
   * This is the ONLY correct way to switch output devices when using a custom Web Audio
   * pipeline — LiveKit's switchActiveDevice('audiooutput') targets <audio> elements
   * which we deliberately kill via MutationObserver.
   */
  async setOutputDevice(deviceId: string): Promise<void> {
    this.desiredOutputDeviceId = deviceId;
    await this.applyOutputDevice();
  }

  private async applyOutputDevice(): Promise<void> {
    if (!this.ctx || !('setSinkId' in this.ctx)) return;
    try {
      const sinkId = this.desiredOutputDeviceId === 'default' ? '' : this.desiredOutputDeviceId;
      await (this.ctx as any).setSinkId(sinkId);
      console.log(`[AudioManager] Output device set to: ${this.desiredOutputDeviceId}`);
    } catch (err) {
      console.error('[AudioManager] Failed to set output device:', err);
    }
  }

  onResumed(cb: () => void) {
    this.listeners.add(cb);
    return () => this.listeners.delete(cb);
  }

  private notifyResumed() {
    this.listeners.forEach(cb => cb());
  }

  async resumeContext(): Promise<void> {
    this.cancelIdleSuspend();
    const ctx = this.ensureContext();
    if (this.resuming) return this.resuming;
    if (ctx.state === 'closed' || (ctx.state === 'running' && !this.suspending && !this.interruptedInVoice)) {
      this.scheduleIdleSuspend();
      return;
    }
    let timer: ReturnType<typeof setTimeout> | undefined;
    let timedOut = false;
    const recover = async () => {
      try {
        // Safari can report running after foregrounding yet leave output silent.
        if (this.interruptedInVoice && ctx.state === 'running') {
          await ctx.suspend();
          if (timedOut) return;
        }
        // The ordinary path queues behind any pending idle suspend without
        // yielding the user gesture.
        await ctx.resume();
        if (!timedOut && ctx.state === 'running') this.interruptedInVoice = false;
      } catch (err) {
        console.error('[AudioManager] Failed to resume context:', err);
      }
    };
    const resume = Promise.race([
      recover(),
      new Promise<void>((resolve) => {
        timer = setTimeout(() => {
          timedOut = true;
          resolve();
        }, RESUME_TIMEOUT_MS);
      }),
    ]).finally(() => {
      clearTimeout(timer);
      this.resuming = null;
      this.scheduleIdleSuspend();
    });
    this.resuming = resume;
    return resume;
  }

  async loadSound(name: string): Promise<AudioBuffer | null> {
    if (this.soundBuffers.has(name)) {
      return this.soundBuffers.get(name)!;
    }

    if (!this.ctx) this.initContext();
    
    try {
      const response = await fetch(`/sounds/${name}.ogg`);
      if (!response.ok) throw new Error(`Failed to load sound: ${name}`);
      const arrayBuffer = await response.arrayBuffer();
      const audioBuffer = await this.ctx!.decodeAudioData(arrayBuffer);
      this.soundBuffers.set(name, audioBuffer);
      return audioBuffer;
    } catch (err) {
      console.error(`[AudioManager] Error loading sound ${name}:`, err);
      return null;
    }
  }

  async playSound(name: string, options: { loop?: boolean; volume?: number; signal?: AbortSignal } = {}): Promise<AudioBufferSourceNode | null> {
    const { signal } = options;
    if (signal?.aborted) return null;
    const releasePlayback = this.acquirePlayback();
    let abortPlayback = releasePlayback;
    let started = false;
    let onAbort: (() => void) | undefined;
    try {
      const prepare = async () => {
        await this.resumeContext();
        return signal?.aborted ? null : this.loadSound(name);
      };
      // A browser resume can wait indefinitely for a gesture. Ring owners
      // can cancel that wait without a late cue waking a newer call.
      const buffer = signal ? await Promise.race([
        new Promise<null>((resolve) => {
          onAbort = () => resolve(null);
          signal.addEventListener('abort', onAbort, { once: true });
        }),
        prepare(),
      ]) : await prepare();
      if (!buffer || !this.ctx || signal?.aborted) return null;

      const source = this.ctx.createBufferSource();
      source.buffer = buffer;
      source.loop = options.loop ?? false;
      const gainNode = this.ctx.createGain();
      const targetVolume = options.volume ?? 0.8;
      abortPlayback = this.trackPlayback(source, gainNode, releasePlayback);

      // Brief fades avoid pops; looping tones have no scheduled tail fade.
      const now = this.ctx.currentTime;
      const fade = 0.01;
      gainNode.gain.setValueAtTime(0, now);
      gainNode.gain.linearRampToValueAtTime(targetVolume, now + fade);
      if (!source.loop && buffer.duration > fade * 2) {
        gainNode.gain.setValueAtTime(targetVolume, now + buffer.duration - fade);
        gainNode.gain.linearRampToValueAtTime(0, now + buffer.duration);
      }
      source.connect(gainNode);
      gainNode.connect(this.masterBoost!);
      source.start(now);
      started = true;
      return source;
    } finally {
      if (onAbort) signal?.removeEventListener('abort', onAbort);
      if (!started) abortPlayback();
    }
  }

  private trackPlayback(source: AudioScheduledSourceNode, gain: GainNode, release: () => void): () => void {
    const end = () => {
      source.disconnect();
      gain.disconnect();
      release();
    };
    // Callers may use onended for their own state; this cleanup is independent.
    source.addEventListener('ended', end, { once: true });
    return () => { source.removeEventListener('ended', end); end(); };
  }

  /**
   * Serialized input device switch.
   * Multiple callers (store, syncMic, UI) may trigger this concurrently.
   * Chaining ensures only one getUserMedia runs at a time, and the second
   * call short-circuits if the first already set the same device.
   */
  async setInputDevice(deviceId: string): Promise<MediaStream | null> {
    const generation = this.inputReleaseGeneration;
    const job = this.inputSwitchChain.then(() => generation === this.inputReleaseGeneration
      ? this._setInputDeviceImpl(deviceId, generation) : null);
    this.inputSwitchChain = job.catch(() => null);
    return job;
  }

  /**
   * Moves a live capture of the default microphone to the device the OS uses
   * by default now. `setInputDevice('default')` cannot: it keeps a stream that
   * is already live. Does nothing when the capture already is on that device,
   * so a devicechange that touched something else causes no gap.
   *
   * The current stream runs until the new one is open, and stays if that
   * fails. The published track is a clone of the graph's output, so it carries
   * the new device without a republish.
   */
  async reacquireDefaultInput(systemDefault: Pick<MediaDeviceInfo, 'groupId' | 'label'>): Promise<void> {
    const generation = this.inputReleaseGeneration;
    const job = this.inputSwitchChain.then(async () => {
      const [track] = this.currentStream?.active ? this.currentStream.getTracks() : [];
      if (generation !== this.inputReleaseGeneration || this.currentInputDeviceId !== 'default' || !track) return null;
      if (track.label === systemDefault.label && track.getSettings().groupId === systemDefault.groupId) return null;
      return this._setInputDeviceImpl('default', generation, true);
    });
    this.inputSwitchChain = job.catch(() => null);
    await job;
  }

  private stopCurrentStream(): void {
    if (!this.currentStream) return;
    // Detach our `onended` handlers BEFORE stopping. `.stop()` synchronously
    // queues an `ended` event on each track; by clearing the listener first
    // we guarantee the deliberate-replace path never notifies subscribers,
    // regardless of microtask/task ordering.
    const oldTracks = this.currentStream.getTracks();
    oldTracks.forEach(t => { t.onended = null; });
    oldTracks.forEach(t => t.stop());
    // Drop the reference immediately so any stray handler that survived
    // (e.g. attached by external code) sees `currentStream` no longer
    // pointing to the old stream and bails out via the identity check.
    this.currentStream = null;
  }

  private async _setInputDeviceImpl(deviceId: string, generation: number, replaceLive = false): Promise<MediaStream | null> {
    if (!this.isInitialized) this.initContext();

    // Skip if already set and stream is active
    if (!replaceLive && this.currentInputDeviceId === deviceId && this.currentStream?.active) {
      return this.currentStream;
    }

    // Re-throw cached denial without firing a second `getUserMedia`.
    // See the `inputDenialError` field comment for rationale.
    if (this.inputDenialError) {
      throw this.inputDenialError;
    }

    const release = this.acquirePlayback();
    this.releasePendingInput = release;
    try {
      if (!replaceLive) this.stopCurrentStream();

      // Chrome AEC stays on during screen share — headphone users unaffected,
      // speaker users get proper echo cancellation.

      // When RNNoise is active, force browser NS off — running both degrades quality.
      // The user's noiseSuppression preference is preserved in the store for when RNNoise is disabled.
      const effectiveNoiseSuppression = this.rnnoiseEnabled ? false : this.voiceNoiseSuppression;

      const constraints = {
        audio: {
          deviceId: deviceId === 'default' ? undefined : { exact: deviceId },
          echoCancellation: this.voiceEchoCancellation,
          noiseSuppression: effectiveNoiseSuppression,
          autoGainControl: this.voiceAutoGainControl,
          // Chromium-specific constraints — belt-and-suspenders to ensure
          // Chrome's internal audio engine respects the standard constraints.
          googEchoCancellation: this.voiceEchoCancellation,
          googAutoGainControl: this.voiceAutoGainControl,
          googNoiseSuppression: effectiveNoiseSuppression,
          googHighpassFilter: false,
          googTypingNoiseDetection: false,
        } as any
      };

      const newStream = await navigator.mediaDevices.getUserMedia(constraints);
      // Permission prompts cannot be cancelled. Stop a late result immediately
      // instead of reconnecting capture after the user has left the call.
      if (generation !== this.inputReleaseGeneration) {
        newStream.getTracks().forEach(track => track.stop());
        return null;
      }
      // Successful acquisition — clear any cached denial so next swap is
      // unimpeded. (Most commonly hit when the user grants permission via
      // the explicit `requestMicPermission` retry path, but also covers
      // OS-level grants between calls.)
      this.inputDenialError = null;
      this.stopCurrentStream();
      this.currentStream = newStream;
      this.currentInputDeviceId = deviceId;
      if (!replaceLive) this.streamGeneration++;

      // Attach upstream-loss detection to every track in the new stream. If the
      // OS / hardware ends a track (unplug, revoke, audio-service crash), the
      // `ended` event fires and we notify subscribers — provided the stream is
      // still the active one (identity check guards against later replacements).
      this.attachInputEndedListeners(newStream);

      if (this.ctx && this.inputGain) {
        if (this.inputSource) {
          this.inputSource.disconnect();
        }
        this.inputSource = this.ctx.createMediaStreamSource(this.currentStream);
        this.inputSource.connect(this.getInputTarget());
      }

      this.notifyInputTrackChanged();
      return this.currentStream;
    } catch (err) {
      if (generation !== this.inputReleaseGeneration) return null;
      console.error('[AudioManager] Failed to set input device:', err);
      // Cache permission denials so syncMic's racing call doesn't fire a
      // second `getUserMedia` while the user is still resolving the first
      // prompt (or on iOS PWA where the second prompt would silently
      // never surface).
      if (err instanceof Error && err.name === 'NotAllowedError') {
        this.inputDenialError = err;
      }
      throw err;
    } finally {
      if (this.releasePendingInput === release) this.releasePendingInput = null;
      release();
    }
  }

  /**
   * Clears the cached `getUserMedia` denial so the next `setInputDevice`
   * call attempts a fresh acquisition. Called from
   * `utils/voice.requestMicPermission` (always invoked from a user
   * gesture) to re-arm the path after a denial. Without this, the cache
   * would suppress the retry and the user would be stuck in listener
   * mode for the rest of the session.
   */
  clearInputDenial(): void {
    this.inputDenialError = null;
  }

  /**
   * Releases the upstream `getUserMedia` capture stream and detaches it from the
   * Web Audio graph. Call this when leaving voice — `Room.disconnect()` only
   * stops the cloned destination-node track published to the room, never the raw mic
   * capture this manager owns, so without this the browser tab / OS keeps the
   * microphone flagged as in-use after the user has left the call.
   *
   * The AudioContext and the rest of the graph are left intact so sound effects
   * (join/leave cues, notifications) keep working. The next `setInputDevice`
   * call re-acquires a fresh stream and rebuilds `inputSource` — the bumped
   * `streamGeneration` guarantees the mic effect republishes rather than
   * short-circuiting on a stale generation match.
   */
  releaseInputStream(): void {
    this.inputReleaseGeneration++;
    if (this.inputSource) {
      this.inputSource.disconnect();
      this.inputSource = null;
    }
    if (this.currentStream) {
      // Detach our `onended` handlers BEFORE stopping so the deliberate-release
      // path never notifies upstream-loss subscribers (see `_setInputDeviceImpl`).
      const tracks = this.currentStream.getTracks();
      tracks.forEach(t => { t.onended = null; });
      tracks.forEach(t => t.stop());
      this.currentStream = null;
    }
    // Clear runtime device identity, not the user's persisted preference.
    // The missing currentStream makes the next join acquire a fresh stream.
    this.currentInputDeviceId = 'default';
    this.streamGeneration++;
    this.releasePendingInput?.();
    this.releasePendingInput = null;
    this.scheduleIdleSuspend();
    this.notifyInputTrackChanged();
  }

  /**
   * Attaches an `onended` listener to every audio track in the supplied stream.
   * The listener identity-checks against `this.currentStream` so it only fires
   * for *unexpected* track loss — deliberate replacement clears the listener and
   * nulls `currentStream` BEFORE stopping, so neither path can leak a false
   * positive into subscribers.
   */
  private attachInputEndedListeners(stream: MediaStream): void {
    for (const track of stream.getTracks()) {
      track.onended = () => {
        // Stream has been replaced (deliberate device change, RNNoise toggle,
        // setVoiceProcessing reset) — this is not a hardware-loss event.
        if (this.currentStream !== stream) return;
        // Drop our reference so any subsequent `hasActiveStream()` check
        // reflects reality, and so a downstream re-acquire attempt via
        // `setInputDevice` does not short-circuit on the stale-but-non-null
        // currentStream.
        this.currentStream = null;
        this.scheduleIdleSuspend();
        this.notifyInputTrackChanged();
        // Reason classification is the consumer's responsibility — they probe
        // `getUserMedia` to distinguish unplug vs revoke vs unavailable. We
        // emit `'unknown'` so the type is still informative if a future caller
        // wires reason inference at this layer.
        const reason: 'unplug' | 'revoke' | 'unknown' = 'unknown';
        // Snapshot listeners before iteration: a subscriber that synchronously
        // unsubscribes during notification (e.g. cleanup-on-disconnect) would
        // otherwise mutate the set mid-iteration.
        const snapshot = Array.from(this.inputTrackEndedListeners);
        for (const cb of snapshot) {
          try { cb(reason); } catch (err) {
            console.error('[AudioManager] inputTrackEnded listener threw:', err);
          }
        }
      };
    }
  }

  /** The live capture track, or null while no microphone is open. */
  getActiveInputTrack(): MediaStreamTrack | null {
    return this.currentStream?.active ? this.currentStream.getTracks()[0] ?? null : null;
  }

  /** Subscribe to a microphone being opened, replaced, released or lost. Returns an unsubscribe. */
  onInputTrackChanged(cb: () => void): () => void {
    this.inputTrackChangedListeners.add(cb);
    return () => { this.inputTrackChangedListeners.delete(cb); };
  }

  private notifyInputTrackChanged(): void {
    for (const cb of Array.from(this.inputTrackChangedListeners)) cb();
  }

  /**
   * Subscribe to upstream input-track-end events. Returns an unsubscribe.
   * Callers should treat `reason` as a hint and probe `getUserMedia` themselves
   * to distinguish unplug from revoke.
   */
  onInputTrackEnded(cb: (reason: 'unplug' | 'revoke' | 'unknown') => void): () => void {
    this.inputTrackEndedListeners.add(cb);
    return () => { this.inputTrackEndedListeners.delete(cb); };
  }

  private getInputTarget(): AudioNode {
    return (this.rnnoiseEnabled && this.rnnoiseNode) ? this.rnnoiseNode : this.inputGain!;
  }

  async setRnnoiseEnabled(enabled: boolean): Promise<void> {
    if (enabled === this.rnnoiseEnabled && this.rnnoiseReady) return;
    if (!this.isInitialized) this.initContext();

    if (enabled && !this.rnnoiseReady) {
      try {
        console.log('[AudioManager] Loading RNNoise worklet...');
        await this.ctx!.audioWorklet.addModule(rnnoiseWorkletPath);

        // loadRnnoise handles SIMD feature detection and returns the right binary
        const wasmBinary = await loadRnnoise({ url: rnnoiseWasmPath, simdUrl: rnnoiseWasmSimdPath });

        this.rnnoiseNode = new RnnoiseWorkletNode(this.ctx!, {
          wasmBinary,
          maxChannels: 1,
        });

        // Explicit mono→stereo: RNNoise outputs 1 channel, so duplicate it
        // to both L and R via a ChannelMergerNode. This is spec-guaranteed
        // stereo, unlike relying on automatic up-mixing which fails in some
        // browsers when the source is an AudioWorkletNode.
        this.stereoMerger = this.ctx!.createChannelMerger(2);
        this.rnnoiseNode.connect(this.stereoMerger, 0, 0); // mono → left
        this.rnnoiseNode.connect(this.stereoMerger, 0, 1); // mono → right
        this.stereoMerger.connect(this.inputGain!);

        this.rnnoiseReady = true;
        console.log('[AudioManager] RNNoise worklet loaded and connected (mono→stereo via ChannelMerger)');
      } catch (err) {
        console.error('[AudioManager] Failed to load RNNoise worklet:', err);
        this.rnnoiseReady = false;
        this.rnnoiseEnabled = false;
        // Fall back to direct wiring
        if (this.inputSource && this.inputGain) {
          this.inputSource.disconnect();
          this.inputSource.connect(this.inputGain);
        }
        return;
      }
    }

    this.rnnoiseEnabled = enabled;

    // Rewire the graph
    if (this.inputSource) {
      this.inputSource.disconnect();
      this.inputSource.connect(this.getInputTarget());
      console.log(`[AudioManager] RNNoise ${enabled ? 'enabled' : 'bypassed'} — inputSource → ${enabled ? 'rnnoiseNode' : 'inputGain'}`);
    }

    // Force track re-publish so LiveKit picks up the new pipeline
    this.streamGeneration++;
    if (this.currentStream) {
      // Detach listeners before stopping (see `_setInputDeviceImpl`).
      const tracks = this.currentStream.getTracks();
      tracks.forEach(t => { t.onended = null; });
      tracks.forEach(t => t.stop());
      this.currentStream = null;
      this.scheduleIdleSuspend();
    }
  }

  isRnnoiseEnabled(): boolean {
    return this.rnnoiseEnabled;
  }

  setInputVolume(volume: number) {
    this.desiredInputVolume = volume;
    if (this.inputGain && this.ctx) {
      const gainValue = volume / 100;
      this.inputGain.gain.setTargetAtTime(gainValue, this.ctx.currentTime, 0.1);
    }
  }

  setVoiceProcessing(opts: { echoCancellation?: boolean; noiseSuppression?: boolean; autoGainControl?: boolean }) {
    let changed = false;
    if (opts.echoCancellation !== undefined && opts.echoCancellation !== this.voiceEchoCancellation) {
      this.voiceEchoCancellation = opts.echoCancellation;
      changed = true;
    }
    if (opts.noiseSuppression !== undefined && opts.noiseSuppression !== this.voiceNoiseSuppression) {
      this.voiceNoiseSuppression = opts.noiseSuppression;
      changed = true;
    }
    if (opts.autoGainControl !== undefined && opts.autoGainControl !== this.voiceAutoGainControl) {
      this.voiceAutoGainControl = opts.autoGainControl;
      changed = true;
    }
    if (changed && this.currentStream) {
      // Detach listeners before stopping (see `_setInputDeviceImpl`).
      const tracks = this.currentStream.getTracks();
      tracks.forEach(t => { t.onended = null; });
      tracks.forEach(t => t.stop());
      this.currentStream = null;
      this.scheduleIdleSuspend();
    }
  }

  getStreamGeneration(): number {
    return this.streamGeneration;
  }

  /**
   * CRITICAL: Always returns a CLONE of the destination track.
   * This prevents LiveKit's cleanup from killing the main singleton track
   * when switching rooms.
   */
  getFreshTrack(): MediaStreamTrack | null {
    if (!this.isInitialized) this.initContext();
    const track = this.inputDestination!.stream.getAudioTracks()[0];
    if (!track) return null;
    return track.clone();
  }

  getAnalyserNode(): AnalyserNode {
    if (!this.isInitialized) this.initContext();
    return this.analyser!;
  }

  /**
   * Loads the voice-gate worklet and splices it between `inputGain` and
   * `inputDestination`. Called once from `initContext`; failures leave the
   * direct wiring in place (no gate, `getVoiceLevel()` stays null).
   *
   * The published mic track is a clone of `inputDestination`'s track, so
   * rewiring upstream of the destination needs no republish.
   */
  private loadVoiceGate(): void {
    if (this.voiceGateLoading || !this.ctx) return;
    const ctx = this.ctx;
    this.voiceGateLoading = (async () => {
      try {
        await ctx.audioWorklet.addModule(voiceGateWorkletPath);
        if (this.ctx !== ctx || !this.inputGain || !this.inputDestination) return;
        const node = new AudioWorkletNode(ctx, VOICE_GATE_PROCESSOR_NAME, {
          numberOfInputs: 1,
          numberOfOutputs: 1,
          processorOptions: { config: this.voiceGateConfig },
        });
        node.port.onmessage = (event: MessageEvent<VoiceGateReport>) => {
          if (event.data?.type !== 'level') return;
          this.publishVoiceLevel({ levelDb: event.data.levelDb, active: event.data.active });
        };
        // Disconnect then connect in the same task: the audio thread picks up
        // both changes together, so no quantum carries the signal twice.
        this.inputGain.disconnect(this.inputDestination);
        this.inputGain.connect(node);
        node.connect(this.inputDestination);
        this.voiceGateNode = node;
        console.log('[AudioManager] Voice gate loaded');
      } catch (err) {
        console.error('[AudioManager] Failed to load voice gate worklet:', err);
      }
    })();
  }

  private publishVoiceLevel(level: VoiceLevel): void {
    this.voiceLevel = level;
    const snapshot = Array.from(this.voiceLevelListeners);
    for (const cb of snapshot) {
      try { cb(level); } catch (err) {
        console.error('[AudioManager] voice level listener threw:', err);
      }
    }
  }

  /**
   * Updates the voice gate's threshold and gating. Kept when the worklet is
   * not loaded yet and handed over as its initial configuration.
   */
  setVoiceGate(config: VoiceGateConfig): void {
    this.voiceGateConfig = { ...config };
    if (this.voiceGateNode) {
      const message: VoiceGateConfigMessage = { type: 'config', config: this.voiceGateConfig };
      this.voiceGateNode.port.postMessage(message);
    }
  }

  /**
   * Latest level and voice activity of the local mic (after input volume and
   * noise suppression, before the gate), or null while the gate worklet is not
   * running.
   */
  getVoiceLevel(): VoiceLevel | null {
    return this.voiceGateNode ? this.voiceLevel : null;
  }

  /** Subscribes to level reports (about 30 per second). Returns an unsubscribe. */
  onVoiceLevel(cb: (level: VoiceLevel) => void): () => void {
    this.voiceLevelListeners.add(cb);
    return () => { this.voiceLevelListeners.delete(cb); };
  }

  /**
   * Ensures the AudioContext exists and returns it.
   * Unlike getContext(), this will never return null — it lazily
   * creates the context if it hasn't been initialised yet.
   * The context may be in 'suspended' state but Web Audio nodes
   * can be created and connected regardless; audio will flow
   * once the context resumes.
   */
  ensureContext(): AudioContext {
    if (!this.ctx) this.initContext();
    return this.ctx!;
  }

  /**
   * Returns the master output bus (masterBoost → masterCompressor → ctx.destination).
   * All audio (remote voice, streams, effects) routes through this node.
   * The +3dB boost raises perceived loudness; the compressor catches peaks.
   * Output device is controlled via setSinkId on the underlying AudioContext.
   */
  getMasterOutput(): AudioNode {
    if (!this.ctx) this.initContext();
    return this.masterBoost!;
  }

  /**
   * True if a live mic stream is currently captured. Used by the global
   * devicechange handler to decide whether to force-reacquire on OS-default
   * change.
   */
  hasActiveStream(): boolean {
    return !!this.currentStream?.active;
  }

  /**
   * Plays a short test tone through the master output bus, exercising the
   * current setSinkId binding. Used by the "Test Sound" button in audio
   * settings to confirm that audio is reaching the chosen output device.
   */
  async playTestTone(): Promise<void> {
    const releasePlayback = this.acquirePlayback();
    let abortPlayback = releasePlayback;
    try {
      await this.resumeContext();
      const ctx = this.ensureContext();
      const oscillator = ctx.createOscillator();
      oscillator.frequency.value = 440;
      const gain = ctx.createGain();
      abortPlayback = this.trackPlayback(oscillator, gain, releasePlayback);
      // Soft envelope to avoid pop on start/stop.
      const now = ctx.currentTime;
      gain.gain.setValueAtTime(0, now);
      gain.gain.linearRampToValueAtTime(0.15, now + 0.02);
      gain.gain.linearRampToValueAtTime(0, now + 0.4);
      oscillator.connect(gain);
      gain.connect(this.masterBoost!);
      oscillator.start(now);
      oscillator.stop(now + 0.45);
    } catch (error) {
      abortPlayback();
      throw error;
    }
  }

  getContext(): AudioContext | null {
    return this.ctx;
  }
}
