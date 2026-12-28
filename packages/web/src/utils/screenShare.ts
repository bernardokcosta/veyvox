import type { CallMedia, Outgoing, OutgoingCodec } from '../voice/callMedia';
import { screenAudioOutgoing, type PictureQuality } from '../voice/encodings';
import { useVoiceStore } from '../stores/voiceStore';
import type { ScreenShareConfig, ScreenShareAudioState } from '../stores/voiceStore';
import { useAuthStore } from '../stores/authStore';
import { getStreamingLimits } from '../stores/settingsStore';
import { resolveScreenShareCodec } from './screenShareCodec';
import { fullLayerImplementation } from './codecAcceleration';
import { broadcastVoiceStatus } from './voice';
import { useUIStore } from '../stores/uiStore';
import { openScreenShareSetup } from '../stores/screenShareSetupStore';
import i18n from '../i18n';
import { isElectron, getElectronAPI } from '../platform/platform';
import {
  acquireAndroidScreenCapture,
  disposeAndroidScreenCapture,
  getAndroidScreenShareCapability,
  isAndroidScreenShareReady,
  isAndroidWebView,
  stopAndroidScreenCapture,
} from '../platform/androidScreenShare';
import { acquireAppExcludedSystemAudio } from './systemAudioSource';
import { acquireSdrScreenCapture, configureSdrScreenCapture, disposeSdrScreenCapture, getSdrCaptureCapability, isSdrScreenCapture, SdrCaptureError } from './sdrScreenCapture';
import { computeScreenShareFallbackLayer, supportsScreenShareFallbackLayer } from './screenShareFallbackLayer';
import type { InstanceStreamingLimits } from '@veyvox/shared';
import {
  STANDARD_RESOLUTIONS, STANDARD_FRAMERATES, WIDTH_MAP,
  BITRATE_MATRIX_KBPS, H264_BITRATE_MATRIX_KBPS,
  type StandardResolution,
} from '@veyvox/shared/src/constants';

export interface ScreenShareBuildResult {
  capture: { width: number; height: number; frameRate: number };
  codec: OutgoingCodec;
  quality: PictureQuality;
  degradationPreference: RTCDegradationPreference;
  contentHint: 'motion' | 'detail';
}

// ---------------------------------------------------------------------------
// Screen share builder: three independent axes, one computed result
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Resolve a matrix cell: admin override first, then default (all in kbps)
// ---------------------------------------------------------------------------

function resolveMatrixKbps(height: number, fps: number, codec: OutgoingCodec, overrides: Record<string, number> | null | undefined): number {
  const key = `${height}_${fps}`;
  if (overrides?.[key] != null) return overrides[key]!;
  const matrix = codec === 'h264' ? H264_BITRATE_MATRIX_KBPS : BITRATE_MATRIX_KBPS;
  return matrix[height]?.[fps] ?? matrix[1080]![60]!;
}

function nearestFramerate(fps: number): number {
  return STANDARD_FRAMERATES.reduce((a, b) => Math.abs(b - fps) < Math.abs(a - fps) ? b : a);
}

// ---------------------------------------------------------------------------
// Native mode — pixel-count-proportional bitrate computation
// ---------------------------------------------------------------------------

function computeNativeBitrate(
  capturedWidth: number,
  capturedHeight: number,
  fps: number,
  codec: OutgoingCodec,
  overrides: Record<string, number> | null | undefined,
): number {
  const capturedPixels = capturedWidth * capturedHeight;

  // Find nearest known resolution tier by pixel count (handles ultrawides correctly)
  let nearestHeight: StandardResolution = 1080;
  let nearestDist = Infinity;
  for (const h of STANDARD_RESOLUTIONS) {
    const knownPixels = WIDTH_MAP[h] * h;
    const dist = Math.abs(capturedPixels - knownPixels);
    if (dist < nearestDist) { nearestDist = dist; nearestHeight = h; }
  }

  // Snap to nearest known framerate
  const nearestFps = nearestFramerate(fps);

  const baseKbps = resolveMatrixKbps(nearestHeight, nearestFps, codec, overrides);
  const nearestPixels = WIDTH_MAP[nearestHeight] * nearestHeight;

  // Scale proportionally by pixel count and framerate — result in kbps
  return Math.round(baseKbps * (capturedPixels / nearestPixels) * (fps / nearestFps));
}

function screenShareBitrateBps(
  config: ScreenShareConfig,
  limits: InstanceStreamingLimits,
  codec: OutgoingCodec,
  source?: { width: number; height: number },
): number {
  const { height, fps, customBitrateKbps } = config;
  const { bitrateMatrixOverrides, minBitrateKbps, maxBitrateKbps } = limits;
  const kbps = customBitrateKbps ?? (height !== 'native'
    ? resolveMatrixKbps(height, fps, codec, bitrateMatrixOverrides)
    : source
      ? computeNativeBitrate(source.width, source.height, fps, codec, bitrateMatrixOverrides)
      : resolveMatrixKbps(2160, nearestFramerate(fps), codec, bitrateMatrixOverrides));
  return Math.min(Math.max(kbps, minBitrateKbps), maxBitrateKbps) * 1000;
}

// ---------------------------------------------------------------------------
// Effective config — the saved choice fitted to the host's limits at use time
// ---------------------------------------------------------------------------

function nearest(values: readonly number[], target: number): number {
  return values.reduce((a, b) => (Math.abs(b - target) < Math.abs(a - target) ? b : a));
}

/**
 * The host's limits without the choices this device cannot capture. Only the
 * Android app has such a ceiling. A host that allows nothing below it keeps its
 * list, and the capture then stays under what was asked for.
 */
export function fitLimitsToDevice(limits: InstanceStreamingLimits): InstanceStreamingLimits {
  const capability = isAndroidWebView() ? getAndroidScreenShareCapability() : null;
  if (!capability) return limits;
  const resolutions = limits.allowedResolutions.filter((r) => r !== 'native'
    && (WIDTH_MAP[r as StandardResolution] ?? Infinity) <= capability.maxWidth);
  const framerates = limits.allowedFramerates.filter((f) => f <= capability.maxFps);
  return {
    ...limits,
    ...(resolutions.length > 0 ? { allowedResolutions: resolutions } : {}),
    ...(framerates.length > 0 ? { allowedFramerates: framerates } : {}),
  };
}

/**
 * The saved config as the stream on this host will use it. Pure, and never
 * written back: the saved choice is the user's, and a strict host (or a
 * stricter home policy) must not overwrite it for every later stream. Only an
 * explicit click in the quality controls saves.
 *
 * - height: nearest allowed numeric height; a disallowed `'native'` becomes the
 *   highest allowed one; with only `'native'` allowed, `'native'`.
 * - fps: nearest allowed frame rate.
 * - customBitrateKbps: null where the host allows no custom bitrate, else
 *   clamped to the host's range.
 * An empty allowlist leaves its value alone. Returns `config` itself when
 * nothing changes, so callers can compare by reference.
 */
export function effectiveScreenShareConfig(
  config: ScreenShareConfig,
  hostLimits: InstanceStreamingLimits,
): ScreenShareConfig {
  const limits = fitLimitsToDevice(hostLimits);
  let { height, fps, customBitrateKbps } = config;
  if (limits.allowedResolutions.length > 0 && !limits.allowedResolutions.includes(height)) {
    const numeric = limits.allowedResolutions.filter((r): r is number => r !== 'native');
    if (numeric.length === 0) height = 'native';
    else height = height === 'native' ? Math.max(...numeric) : nearest(numeric, height);
  }
  if (limits.allowedFramerates.length > 0 && !limits.allowedFramerates.includes(fps)) {
    fps = nearest(limits.allowedFramerates, fps);
  }
  if (customBitrateKbps != null) {
    customBitrateKbps = limits.allowCustomBitrate
      ? Math.min(Math.max(customBitrateKbps, limits.minBitrateKbps), limits.maxBitrateKbps)
      : null;
  }
  if (height === config.height && fps === config.fps && customBitrateKbps === config.customBitrateKbps) return config;
  return { ...config, height, fps, customBitrateKbps };
}

/** @param live the capture being sent; without it, what a share would start with. */
export function buildScreenShareOptions(savedConfig: ScreenShareConfig, live?: MediaStreamTrack): ScreenShareBuildResult {
  const limits = getStreamingLimits();
  const config = effectiveScreenShareConfig(savedConfig, limits);
  const { height, fps, mode } = config;
  const isNative = height === 'native';
  const codec = resolveScreenShareCodec(config.codec);
  // Only a live share is held back; the setup preview shows the user's choice.
  // The bitrate stays that of the chosen rate, so fewer frames look better.
  const fpsCap = live ? useVoiceStore.getState().screenShareFpsCap : null;
  const liveFps = fpsCap === null ? fps : Math.min(fps, fpsCap);
  const captured = live?.getSettings();
  const source = isNative && captured?.width && captured.height
    ? { width: captured.width, height: captured.height } : undefined;

  return {
    // Sentinel 0 for native (caller skips the resolution constraint)
    capture: {
      width: isNative ? 0 : WIDTH_MAP[height as StandardResolution] ?? 1920,
      height: isNative ? 0 : height,
      frameRate: liveFps,
    },
    codec,
    quality: { maxBitrate: screenShareBitrateBps(config, limits, codec, source), maxFramerate: liveFps },
    degradationPreference: mode === 'text' ? 'maintain-resolution' : 'balanced',
    contentHint: mode === 'text' ? 'detail' : 'motion',
  };
}

/** Set while a game shares the upload (utils/shareUplink.ts). Never the saved choice. */
let screenShareBitrateLimit: number | null = null;
/** For a capture that does not tell its size. */
const ASSUMED_LONG_SIDE = 1920;
/** Text on a new share is readable at once, instead of after the estimate has grown from nothing. */
const START_KBPS = 1000;

function screenOutgoing(track: MediaStreamTrack, { codec, quality, degradationPreference }: ScreenShareBuildResult): Outgoing {
  const { width, height } = track.getSettings();
  const longSide = Math.max(width ?? 0, height ?? 0) || ASSUMED_LONG_SIDE;
  const full = { ...quality, maxBitrate: Math.min(quality.maxBitrate, screenShareBitrateLimit ?? Infinity) };
  // Needs the real captured size: a shared window can be any size, whatever was asked for.
  const light = supportsScreenShareFallbackLayer(codec) ? computeScreenShareFallbackLayer({ width, height }, full) : null;
  return {
    track,
    codec,
    degradationPreference,
    codecOptions: { videoGoogleStartBitrate: START_KBPS },
    encodings: [...(light ? [light] : []), { ...full, scaleResolutionDownBy: 1 }],
    sizes: [...(light ? [Math.round(longSide / light.scaleResolutionDownBy)] : []), longSide],
  };
}

// ---------------------------------------------------------------------------
// Capture constraints — the one place that turns config into getDisplayMedia input
// ---------------------------------------------------------------------------

function buildCaptureConstraints(config: ScreenShareConfig, opts: ScreenShareBuildResult): DisplayMediaStreamOptions {
  const video: MediaTrackConstraints = { frameRate: { ideal: opts.capture.frameRate } };
  // Native mode: no resolution constraint so the display captures at full size
  if (opts.capture.width > 0 && opts.capture.height > 0) {
    video.width = { ideal: opts.capture.width };
    video.height = { ideal: opts.capture.height };
  }
  return {
    video,
    audio: config.shareAudio ? {
      // Request own-playback exclusion where supported; custom Electron picker needs 43.4+
      // @ts-ignore — restrictOwnAudio is not yet in all TS type definitions
      restrictOwnAudio: true,
      echoCancellation: false,
      noiseSuppression: false,
      autoGainControl: false,
      channelCount: 2,
    } : false,
  };
}

// ---------------------------------------------------------------------------
// Stage — capture without publishing.
//
// Every screen share starts here, on every platform. Browsers open their native
// prompt; Electron's main process answers the request from the renderer's
// preselected source (see ScreenShareSetup). The returned stream is previewed
// in the setup screen and only reaches the room via publishScreenShare(), so
// cancelling the setup never sends a frame.
// ---------------------------------------------------------------------------

export function isScreenCaptureSupported(): boolean {
  // Android System WebView must negotiate the native MediaProjection bridge
  // (`screen-share-v1`) and never fall back to `getDisplayMedia`.
  if (isAndroidWebView()) return isAndroidScreenShareReady();
  return typeof navigator !== 'undefined' && !!navigator.mediaDevices?.getDisplayMedia;
}

/**
 * The user dismissed the picker rather than hitting a real failure. Both names
 * occur in the wild: Chromium raises NotAllowedError, Firefox and the Wayland
 * portal raise AbortError. Shared so a cancellation never also reports a fault.
 */
export function isCaptureCancellation(err: unknown): boolean {
  if (!(err instanceof Error)) return false;
  return err.name === 'NotAllowedError' || err.name === 'AbortError';
}

/** Must run inside a user gesture in browsers (getDisplayMedia requires transient activation). */
export interface StageScreenCaptureOptions {
  forceSdr?: boolean;
  signal?: AbortSignal;
}

export async function stageScreenCapture(options: StageScreenCaptureOptions = {}): Promise<MediaStream> {
  const config = useVoiceStore.getState().screenShareConfig;
  const opts = buildScreenShareOptions(config);
  if (!isScreenCaptureSupported()) {
    throw new DOMException('getDisplayMedia is not available', 'NotSupportedError');
  }
  let stream: MediaStream | null = null;
  try {
    if (options.signal?.aborted) throw new DOMException('Capture cancelled', 'AbortError');
    if (isAndroidWebView()) {
      // A phone's screen stands upright, so the size bounds its longer side.
      const longSide = Math.max(opts.capture.width, opts.capture.height) || getAndroidScreenShareCapability()?.maxHeight || 1280;
      stream = await acquireAndroidScreenCapture(
        { width: longSide, height: longSide, frameRate: opts.capture.frameRate },
        options.signal,
      );
      const video = stream.getVideoTracks()[0];
      if (video) video.contentHint = opts.contentHint;
      return stream;
    }
    const capability = config.forceSdr === true || options.forceSdr === true ? await getSdrCaptureCapability() : null;
    const forceSdr = options.forceSdr ?? (config.forceSdr === true
      && (getElectronAPI()?.platform === 'win32' || capability?.supported === true));
    if (forceSdr && !capability?.supported) throw new SdrCaptureError('unsupported');
    // Where the desktop app can build the system audio without Veyvox's own
    // playback, that track stands in for the loopback one.
    const ownFree = config.shareAudio ? await acquireAppExcludedSystemAudio() : null;
    try {
      if (options.signal?.aborted) throw new DOMException('Capture cancelled', 'AbortError');
      stream = await navigator.mediaDevices.getDisplayMedia(
        buildCaptureConstraints(ownFree ? { ...config, shareAudio: false } : config, opts),
      );
    } catch (err) {
      ownFree?.stop();
      throw err;
    }
    if (ownFree) stream.addTrack(ownFree);
    if (options.signal?.aborted) throw new DOMException('Capture cancelled', 'AbortError');
    if (forceSdr) {
      stream = await acquireSdrScreenCapture(stream, opts.capture, options.signal);
      if (stream.getVideoTracks()[0]?.readyState !== 'live') throw new SdrCaptureError('source-ended');
      stream.getVideoTracks()[0]?.addEventListener('ended', () => {
        useUIStore.getState().addToast(i18n.t('voice:streamSettings.forceSdrReselect'), 'warning', 8000);
      }, { once: true });
    }
    const video = stream.getVideoTracks()[0];
    if (video) video.contentHint = opts.contentHint;
    return stream;
  } catch (err) {
    if (stream) stopStagedCapture(stream);
    // Loopback unsupported (Linux without pulse, macOS without Catap) makes
    // the whole getDisplayMedia call reject. No auto-retry: the picker
    // selection was consumed, retrying would re-prompt it.
    if (err instanceof SdrCaptureError) {
      useUIStore.getState().addToast(i18n.t('voice:streamSettings.forceSdrFailed'), 'warning', 8000);
    } else if (config.shareAudio && !isCaptureCancellation(err)) {
      useUIStore.getState().addToast(
        i18n.t('voice:screenPicker.audioCaptureFailed'),
        'warning',
        8000,
      );
    }
    throw err;
  }
}

/**
 * Re-apply the current config to a staged (unpublished) capture. Cheap: the
 * track is local only, so nothing is negotiated. Lets the setup screen
 * reflect quality changes in the preview before anything is sent.
 */
export async function applyStagedCaptureConfig(stream: MediaStream): Promise<void> {
  const track = stream.getVideoTracks()[0];
  if (!track || track.readyState !== 'live' || isAndroidWebView()) return;
  const config = useVoiceStore.getState().screenShareConfig;
  const opts = buildScreenShareOptions(config);
  try {
    if (await configureSdrScreenCapture(stream, opts.capture)) { track.contentHint = opts.contentHint; return; }
  } catch (error) { stopStagedCapture(stream); throw error; }
  const constraints = buildCaptureConstraints(config, opts).video;
  try {
    if (typeof constraints === 'object') await track.applyConstraints(constraints);
  } catch (err) {
    console.warn('[ScreenShare] Failed to apply staged constraints:', err);
  }
  track.contentHint = opts.contentHint;
}

export function stopStagedCapture(stream: MediaStream | null | undefined): void {
  disposeSdrScreenCapture(stream);
  disposeAndroidScreenCapture(stream);
  stream?.getTracks().forEach((t) => { if (t.readyState !== 'ended') t.stop(); });
}

/** Gives a running capture the size, rate and content hint of the current choice. */
async function configureLiveCapture(track: MediaStreamTrack, { capture, contentHint }: ScreenShareBuildResult): Promise<void> {
  try {
    // The phone captures at its own shape; constraints would crop it.
    if (!isAndroidWebView() && !await configureSdrScreenCapture(track, capture)) {
      await track.applyConstraints({
        // Native mode: the frame rate only, never 0 as a size
        ...(capture.width > 0 && capture.height > 0
          && { width: { ideal: capture.width }, height: { ideal: capture.height } }),
        frameRate: { ideal: capture.frameRate, min: 15 },
      });
    }
  } catch (err) {
    // What is captured and how it is encoded are independent: a browser that
    // refuses one constraint still gets the new bitrate.
    console.warn('[ScreenShare] Failed to apply capture constraints:', err);
  }
  track.contentHint = contentHint;
}

// ---------------------------------------------------------------------------
// Live share: from Start to whatever ends it
// ---------------------------------------------------------------------------

type ScreenSharePickerMode = 'app' | 'system';

export interface PublishScreenShareOptions {
  /**
   * The desktop source id the capture was taken from, when the app listed it
   * (ScreenShareSetup's `selectedId`). Lets System Audio be added to the
   * running share later without a prompt. Null for browser and portal captures.
   */
  sourceId?: string | null;
  /** Who picked the source (`getScreenSharePickerMode`); only `'app'` can be preselected again. */
  pickerMode?: ScreenSharePickerMode | null;
}

interface LiveShare {
  media: CallMedia;
  stream: MediaStream;
  video: MediaStreamTrack;
  codec: OutgoingCodec;
  layers: number;
  source: { id: string; pickerMode: ScreenSharePickerMode | null } | null;
  /** Audio withdrawn by the toggle, kept only where it cannot be captured again. */
  heldAudio: MediaStreamTrack | null;
}

/** The share this client sends. It outlives a new start of the media connection (`CallMedia`). */
let live: LiveShare | null = null;

/**
 * Sends a staged capture to the call. The capture belongs to the share from here,
 * whether or not it succeeds. False if the share did not start.
 */
export async function publishScreenShare(
  media: CallMedia,
  stream: MediaStream,
  options: PublishScreenShareOptions = {},
): Promise<boolean> {
  const video = stream.getVideoTracks()[0];
  if (!video || video.readyState !== 'live' || media.state === 'closed') {
    stopStagedCapture(stream);
    return false;
  }
  const opts = buildScreenShareOptions(useVoiceStore.getState().screenShareConfig, video);
  video.contentHint = opts.contentHint;
  const outgoing = screenOutgoing(video, opts);
  const share: LiveShare = {
    media, stream, video,
    codec: opts.codec,
    layers: outgoing.encodings.length,
    source: options.sourceId ? { id: options.sourceId, pickerMode: options.pickerMode ?? null } : null,
    heldAudio: null,
  };
  if (live) {
    endScreenShare(live.media);
  }
  live = share;
  // The stop bar of the browser or the system, or a shared window that was closed.
  video.addEventListener('ended', () => {
    if (live === share) {
      endScreenShare(media);
    }
  });

  try {
    await media.publish('screen', outgoing);
  } catch (err) {
    console.error('[ScreenShare] Failed to publish screen share:', err);
    if (live === share) {
      live = null;
    }
    stopStagedCapture(stream);
    return false;
  }
  if (live !== share) {
    // Stopped, or the call was left, while it was starting.
    stopStagedCapture(stream);
    return false;
  }

  const userId = useAuthStore.getState().user?.id;
  if (userId) {
    useVoiceStore.getState().watchStream(userId);
  }
  useVoiceStore.setState({ isScreenSharing: true, screenShareSdr: isSdrScreenCapture(stream) });
  await startScreenShareAudio(share);
  if (opts.codec === 'h264') {
    warnOfSoftwareEncoder(share);
  }
  return live === share;
}

/** Brings the live share in line with the current choices, without ending it. */
export async function updateScreenShare(media: CallMedia): Promise<void> {
  const share = live;
  if (share?.media !== media) {
    return;
  }
  await syncScreenShareAudio(media);
  const config = useVoiceStore.getState().screenShareConfig;
  await configureLiveCapture(share.video, buildScreenShareOptions(config, share.video));
  if (live === share) {
    await sendWithCurrentQuality(share);
  }
}

async function sendWithCurrentQuality(share: LiveShare): Promise<void> {
  const opts = buildScreenShareOptions(useVoiceStore.getState().screenShareConfig, share.video);
  const outgoing = screenOutgoing(share.video, opts);
  if (share.codec === opts.codec && share.layers === outgoing.encodings.length) {
    await share.media.setQuality('screen', outgoing);
    return;
  }
  // Only these two are settled when a picture starts. The capture goes on.
  share.codec = opts.codec;
  share.layers = outgoing.encodings.length;
  try {
    await share.media.publish('screen', outgoing);
  } catch (err) {
    console.error('[ScreenShare] Failed to publish the share again:', err);
    if (live === share) {
      endScreenShare(share.media);
    }
  }
}

/** Holds the live screen share under `bps`; null lifts it. False without a share to hold. */
export async function limitScreenShareBitrate(bps: number | null): Promise<boolean> {
  // Without a share there is nothing to hold back, but lifting it counts for the next one.
  if (!live && bps !== null) {
    return false;
  }
  if (bps === screenShareBitrateLimit) {
    return true;
  }
  screenShareBitrateLimit = bps;
  if (live) {
    await sendWithCurrentQuality(live);
  }
  return true;
}

export function stopScreenShare(media: CallMedia): void {
  if (live?.media === media) {
    endScreenShare(media);
  }
}

/** Stop, then reopen the setup screen. */
export function changeScreenShare(media: CallMedia): void {
  stopScreenShare(media);
  openScreenShareSetup();
}

/**
 * The one end of a share, whoever ended it: the person, the stop bar of the system, a
 * source that went away, a server that does not allow it any more, or the call itself.
 * @param announce tells people outside the call too (channel lists, join sheets).
 */
export function endScreenShare(media: CallMedia, { announce = true } = {}): void {
  const share = live;
  if (share?.media !== media) {
    return;
  }
  live = null;
  share.heldAudio?.stop();
  for (const source of ['screen', 'screen_audio'] as const) {
    media.unpublish(source).catch((err: unknown) => {
      console.error(`[ScreenShare] Failed to unpublish ${source}:`, err);
    });
  }
  stopStagedCapture(share.stream);
  if (isAndroidWebView()) {
    stopAndroidScreenCapture();
  }
  const userId = useAuthStore.getState().user?.id;
  if (userId) {
    useVoiceStore.getState().unwatchStream(userId);
  }
  useVoiceStore.setState({ isScreenSharing: false, screenShareSdr: false, screenShareAudio: null });
  if (announce) {
    broadcastVoiceStatus();
  }
}

// ---------------------------------------------------------------------------
// Live system audio: the System Audio toggle while a share is running
//
//   off: the audio is withdrawn. On the desktop app, which can capture
//        loopback audio again without a prompt, the track is stopped, so
//        nothing stays captured. Where it cannot (browsers, portal and
//        prompted pickers) the track is set aside: still captured, sent
//        nowhere, so turning it back on does not need a new capture.
//   on:  a set-aside track is sent again. With none, the desktop app takes a
//        second capture of the same source for its loopback audio alone
//        (preselected, so no picker) and drops that capture's video.
//        Elsewhere the state is `unavailable` and the switch says so.
// ---------------------------------------------------------------------------

/** A loopback capture that has not answered by then is given up on. */
export const SCREEN_SHARE_AUDIO_CAPTURE_TIMEOUT_MS = 10_000;

function liveOrNull(track: MediaStreamTrack | null): MediaStreamTrack | null {
  return track && track.readyState === 'live' ? track : null;
}

/**
 * Whether loopback audio can be added later, without a prompt, to a share of
 * this source: only the desktop app can, only for a source it listed itself
 * (picker mode `'app'`; a portal or an unknown mode would prompt again), and
 * only on a build that can preselect. The setup screen asks the same question
 * before Start.
 */
export function canAddScreenShareAudioLater(
  sourceId: string | null,
  pickerMode: ScreenSharePickerMode | null,
): boolean {
  return sourceId !== null
    && pickerMode === 'app'
    && isElectron()
    && isScreenCaptureSupported()
    && typeof getElectronAPI()?.preselectScreenSource === 'function';
}

/** The share's source, when audio can be added to it. */
function acquirableSourceId({ source }: LiveShare): string | null {
  return source && canAddScreenShareAudioLater(source.id, source.pickerMode) ? source.id : null;
}

/** The state of a share whose audio is not sent. */
function idleScreenShareAudioState(share: LiveShare): ScreenShareAudioState {
  if (liveOrNull(share.heldAudio)) {
    return 'held';
  }
  return acquirableSourceId(share) !== null ? 'acquirable' : 'unavailable';
}

/**
 * Audio the toggle withdrew: stopped where it can be captured again silently,
 * kept (captured, sent nowhere) only where it cannot.
 */
function setAsideScreenShareAudio(share: LiveShare, track: MediaStreamTrack): void {
  if (live !== share || acquirableSourceId(share) !== null) {
    track.stop();
    return;
  }
  if (share.heldAudio && share.heldAudio !== track) {
    share.heldAudio.stop();
  }
  share.heldAudio = track;
}

function setScreenShareAudioState(share: LiveShare, state: ScreenShareAudioState): void {
  if (live === share) {
    useVoiceStore.setState({ screenShareAudio: state });
  }
}

/** Sends the audio that was captured with the picture, if the toggle still wants it. */
async function startScreenShareAudio(share: LiveShare): Promise<void> {
  const captured = share.stream.getAudioTracks().find((track) => track.readyState === 'live');
  if (!captured) {
    setScreenShareAudioState(share, idleScreenShareAudioState(share));
    return;
  }
  if (useVoiceStore.getState().screenShareConfig.shareAudio) {
    await sendScreenShareAudio(share, captured);
    return;
  }
  setAsideScreenShareAudio(share, captured);
  setScreenShareAudioState(share, idleScreenShareAudioState(share));
}

async function sendScreenShareAudio(share: LiveShare, track: MediaStreamTrack): Promise<void> {
  try {
    await share.media.publish('screen_audio', screenAudioOutgoing(track));
  } catch (err) {
    setAsideScreenShareAudio(share, track);
    failScreenShareAudio(share, err);
    return;
  }
  if (live !== share) {
    track.stop();
    return;
  }
  track.addEventListener('ended', () => {
    if (live === share && share.media.sending('screen_audio') === track) {
      void share.media.unpublish('screen_audio');
      screenShareAudioEnded(share.media);
    }
  });
  setScreenShareAudioState(share, 'published');
}

/** The audio stopped without the toggle: the switch must not read on while nothing is sent. */
export function screenShareAudioEnded(media: CallMedia): void {
  if (live?.media === media) {
    setScreenShareAudioState(live, idleScreenShareAudioState(live));
  }
}

/**
 * Resolve with `promise` if it settles within `ms`, else reject with a
 * TimeoutError; a result that arrives after that is handed to `discard`.
 */
function settleWithin<T>(promise: Promise<T>, ms: number, discard: (late: T) => void): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    let settled = false;
    const timer = setTimeout(() => {
      settled = true;
      reject(new DOMException('The capture did not answer in time', 'TimeoutError'));
    }, ms);
    promise.then(
      (value) => {
        if (settled) { discard(value); return; }
        settled = true;
        clearTimeout(timer);
        resolve(value);
      },
      (err: unknown) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        reject(err);
      },
    );
  });
}

/**
 * Take loopback audio for the running share: preselect the same source with
 * audio, capture it again, and keep only the audio track. The main process
 * answers a preselected request without a picker.
 */
async function acquireScreenShareAudio(sourceId: string): Promise<MediaStreamTrack> {
  const api = getElectronAPI();
  if (!api?.preselectScreenSource) throw new DOMException('Source preselection is not available', 'NotSupportedError');
  const ownFree = await acquireAppExcludedSystemAudio();
  if (ownFree) return ownFree;
  await api.preselectScreenSource(sourceId, true);
  const config = useVoiceStore.getState().screenShareConfig;
  const stream = await navigator.mediaDevices.getDisplayMedia(
    buildCaptureConstraints({ ...config, shareAudio: true }, buildScreenShareOptions(config)),
  );
  stream.getVideoTracks().forEach((t) => t.stop());
  const audio = stream.getAudioTracks().find((t) => t.readyState === 'live');
  if (!audio) {
    stopStagedCapture(stream);
    throw new DOMException('The capture returned no audio track', 'NotFoundError');
  }
  return audio;
}

/** Adding audio failed: the toggle goes back to what is actually sent, and says why. */
function failScreenShareAudio(share: LiveShare, err: unknown): void {
  if (live !== share) {
    return;
  }
  console.warn('[ScreenShare] Could not add system audio to the live share:', err);
  useVoiceStore.getState().setScreenShareConfig({ shareAudio: false });
  setScreenShareAudioState(share, idleScreenShareAudioState(share));
  useUIStore.getState().addToast(i18n.t('voice:streamSettings.systemAudioAddFailed'), 'warning', 8000);
}

/**
 * Make the live share's audio match the System Audio toggle. Idempotent;
 * callers serialize it with the other live-config updates.
 */
export async function syncScreenShareAudio(media: CallMedia): Promise<void> {
  const share = live;
  if (share?.media !== media) {
    return;
  }
  const wantsAudio = () => useVoiceStore.getState().screenShareConfig.shareAudio;
  const sent = media.sending('screen_audio');

  if (sent) {
    if (!wantsAudio()) {
      await media.unpublish('screen_audio', { keepTrack: true });
      setAsideScreenShareAudio(share, sent);
      setScreenShareAudioState(share, idleScreenShareAudioState(share));
    }
    return;
  }
  if (!wantsAudio()) {
    setScreenShareAudioState(share, idleScreenShareAudioState(share));
    return;
  }

  const held = liveOrNull(share.heldAudio);
  if (held) {
    share.heldAudio = null;
    await sendScreenShareAudio(share, held);
    return;
  }

  const sourceId = acquirableSourceId(share);
  if (sourceId === null) {
    setScreenShareAudioState(share, 'unavailable');
    return;
  }
  setScreenShareAudioState(share, 'acquiring');
  let track: MediaStreamTrack;
  try {
    // Bounded: this runs on the queue every live-settings change waits on.
    track = await settleWithin(
      acquireScreenShareAudio(sourceId),
      SCREEN_SHARE_AUDIO_CAPTURE_TIMEOUT_MS,
      (late) => late.stop(),
    );
  } catch (err) {
    failScreenShareAudio(share, err);
    return;
  }
  // The share ended, or audio was turned off again, while the capture was taken.
  if (live !== share || !wantsAudio()) {
    setAsideScreenShareAudio(share, track);
    setScreenShareAudioState(share, idleScreenShareAudioState(share));
    return;
  }
  await sendScreenShareAudio(share, track);
}

// ---------------------------------------------------------------------------
// Encoder check: Chromium names the encoder some seconds after the start
// ---------------------------------------------------------------------------

const ENCODER_CHECKS_MS = [1_000, 4_000, 8_000] as const;

/** Only the full layer is worth a warning; the light copy in software costs little. */
export function isSoftwareH264(encoderImpl: string | null): boolean {
  return encoderImpl !== null && /openh264/i.test(fullLayerImplementation(encoderImpl));
}

async function readEncoder(media: CallMedia): Promise<string | null> {
  const sent = media.statSources().find(({ direction, source }) => direction === 'send' && source === 'screen');
  let implementation: string | null = null;
  (await sent?.getStats())?.forEach((report: { type: string; encoderImplementation?: string }) => {
    if (report.type === 'outbound-rtp') {
      implementation = report.encoderImplementation ?? implementation;
    }
  });
  return implementation;
}

function warnOfSoftwareEncoder(share: LiveShare): void {
  let hasWarned = false;
  for (const delay of ENCODER_CHECKS_MS) {
    setTimeout(async () => {
      if (hasWarned || live !== share) {
        return;
      }
      try {
        if (isSoftwareH264(await readEncoder(share.media)) && !hasWarned) {
          hasWarned = true;
          useUIStore.getState().addToast(i18n.t('voice:streamSettings.softwareH264Fallback'), 'warning', 8000);
        }
      } catch {
        // Not critical: the connection details still show what the browser says.
      }
    }, delay);
  }
}
