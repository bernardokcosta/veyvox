import { create } from 'zustand';
import { persist, createJSONStorage } from 'zustand/middleware';
import type { ParticipantInfo } from '../hooks/useLiveKit';
import type { ServerEvent, VoiceUserStatus } from '@veyvox/shared';
import { AudioManager } from '../audio/AudioManager';
import { useSpaceStore } from './spaceStore';
import { clampThresholdDb, VOICE_GATE_DEFAULT_THRESHOLD_DB } from '../audio/voiceGate';
import { useAuthStore } from './authStore';
import { isElectron } from '../platform/platform';
import { NOTHING_HIDDEN, type OwnViewHidden } from '../utils/ownView';
import { EMPTY_ARRANGEMENT, type TileArrangement, type VoiceLayout } from '../utils/tileArrangement';
import { voiceFlagKey } from '../utils/permissionMute';
import { normalizeReceiveVideoMode, type ReceiveVideoMode } from '../utils/receiveVideoMode';
import { AUTO_SCREEN_SHARE_QUALITY, normalizeScreenShareCodec, type ScreenShareCodecPreference } from '../utils/screenShareCodec';

export interface ScreenShareConfig {
  height: number | 'native';
  fps: number;
  mode: 'gaming' | 'text';
  customBitrateKbps: number | null;
  shareAudio: boolean;
  forceSdr: boolean;
  codec: ScreenShareCodecPreference;
}

/** The member's camera quality choice: capture height, framerate and an optional bitrate override. */
export interface CameraConfig {
  height: number;
  fps: number;
  customBitrateKbps: number | null;
}

/**
 * What the live screen share has in the way of system audio. Kept apart from
 * `ScreenShareConfig.shareAudio`, which is the user's preference: a share can
 * want audio and have none (a browser capture without it, a failed loopback).
 *
 * - `published`: the audio track is on the publication.
 * - `held`: captured, but withdrawn by the toggle; turning it on republishes it.
 * - `acquiring`: a loopback capture for the running share is being taken.
 * - `acquirable`: nothing captured, and the desktop app can add loopback audio
 *   for the same source without a prompt.
 * - `unavailable`: nothing captured and no silent way to add it (browsers
 *   grant audio only with the capture; portal and prompted desktop pickers
 *   would ask again).
 */
export type ScreenShareAudioState = 'published' | 'held' | 'acquiring' | 'acquirable' | 'unavailable';

export type VoiceConnectionStatus = 'disconnected' | 'connecting' | 'connected' | 'reconnecting';

/** Every call slot names its own native DM; signaling never carries a media token. */
export interface DmCallRef { dmChannelId: string }
/**
 * Bounds of the click window that tells a single click on a voice channel
 * (ask for confirmation) from a double click (join at once). The browser does
 * not expose the OS double-click interval, so the user sets it.
 */
export const VOICE_JOIN_CLICK_DELAY_MIN_MS = 100;
export const VOICE_JOIN_CLICK_DELAY_MAX_MS = 1000;
export const VOICE_JOIN_CLICK_DELAY_DEFAULT_MS = 250;

/** Clamp a stored or typed click window into its bounds; anything not a finite number falls back to the default. */
export function clampVoiceJoinClickDelay(ms: unknown): number {
  if (typeof ms !== 'number' || !Number.isFinite(ms)) return VOICE_JOIN_CLICK_DELAY_DEFAULT_MS;
  return Math.min(VOICE_JOIN_CLICK_DELAY_MAX_MS, Math.max(VOICE_JOIN_CLICK_DELAY_MIN_MS, Math.round(ms)));
}

/** A call ringing in. */
export type IncomingDmCall = DmCallRef & {
  callerId: string;
  callerName: string;
};

/** A call this client placed that nobody answered yet. It is always hosted on the conversation's instance. */
export interface OutgoingDmCall {
  dmChannelId: string;
  /** The caller asked for a video call: the camera goes on once the call connects. */
  withCamera: boolean;
}

export type ActiveDmCall = DmCallRef;
export type VoiceConnectionQuality = 'excellent' | 'good' | 'poor' | 'lost' | 'unknown';

export interface VoiceConnectOptions {
  /**
   * This is a return to a call the user already was in: when it fails, the
   * channel or DM call stays selected for another try. A first join that
   * fails leaves voice instead. A refusal (no access, no such channel) leaves
   * in both cases.
   */
  keepIntent?: boolean;
  /** Started by utils/voiceAutoRejoin.ts. Any other connect cancels a pending automatic rejoin. */
  auto?: boolean;
}
export type VoiceConnectFn = (channelId: string, isDm?: boolean, options?: VoiceConnectOptions) => Promise<void>;

export interface VoiceChannelElapsed {
  /** Whole seconds reported by the server when this snapshot was received. */
  elapsedSeconds: number;
  /** Local receipt time; only subsequent progression uses the client clock. */
  observedAt: number;
}

export interface VoiceState {
  voiceUsers: Map<string, string[]>; // channelId → userIds
  voiceChannelElapsedSeconds: Map<string, VoiceChannelElapsed>; // channelId → server duration + local observation time
  currentVoiceChannelId: string | null;
  isMuted: boolean;
  isDeafened: boolean;
  isCameraOn: boolean;
  isScreenSharing: boolean;
  /** System audio of the live share; null while not sharing. Not persisted. */
  screenShareAudio: ScreenShareAudioState | null;
  /** Actual local video mode, separate from the saved next-capture preference. */
  screenShareSdr: boolean;
  /**
   * Frame rate ceiling while this computer cannot keep up with the live share
   * (utils/screenShareGovernor.ts). Session only: never the saved choice.
   */
  screenShareFpsCap: number | null;
  participants: ParticipantInfo[];
  speakingParticipantIds: Set<string>;
  speakingUserIds: Set<string>;
  connectionError: string | null;
  isLiveKitConnected: boolean;
  voiceConnectionStatus: VoiceConnectionStatus;
  /** The call was lost to the network and the client is about to rejoin it (utils/voiceAutoRejoin.ts). Not persisted. */
  voiceRejoinPending: boolean;
  setVoiceConnectionStatus: (status: VoiceConnectionStatus) => void;
  connectionQuality: VoiceConnectionQuality;
  connectionQualities: Map<string, VoiceConnectionQuality>;
  setConnectionQuality: (q: VoiceConnectionQuality, identity?: string) => void;
  inputVolume: number;  // 0-200 (100 = default)
  outputVolume: number; // 0-200 (100 = default)
  inputDeviceId: string;
  outputDeviceId: string;
  cameraDeviceId: string | null; // null = auto-select on next camera enable
  /** The camera of a phone, where `cameraDeviceId` is not used (utils/cameraSource.ts). */
  cameraFacing: 'user' | 'environment';
  /**
   * The microphone bitrate ceiling, in kbps, that the admin set on the space
   * voice channel this client is in; null in a DM call or on a server that
   * predates the setting. Written when joining and by `channel_updated`, and
   * read by `useLiveKit`, which applies it to the live microphone. Not persisted.
   */
  channelVoiceBitrateKbps: number | null;
  /**
   * A 1-on-1 with one member left: when the room ends unless someone rejoins,
   * keyed by DM channel id. Written by `dm_call_waiting` and the ready
   * snapshot; cleared by a null event or a room that is gone. Not persisted.
   */
  dmWaitingUntil: Map<string, number>;
  /** Conversation IDs awaiting an ordered acknowledgment after a local DM end. */
  pendingDmCancels: ReadonlySet<string>;
  focusedParticipantId: string | null;
  /** How the call surface lays out its tiles on desktop. Persisted. */
  voiceLayout: VoiceLayout;
  /** Where the user put the tiles in this call; forgotten when the call ends. */
  tileArrangement: TileArrangement;
  hideNonVideoParticipants: boolean;
  screenShareConfig: ScreenShareConfig;
  cameraConfig: CameraConfig;
  /**
   * The source shared last time, so the setup screen can stage it again
   * without being asked. Desktop only: browsers do not let the page name a
   * source. Screen ids survive a restart, window ids do not, so a remembered
   * window simply stops matching and the grid is shown instead.
   */
  lastScreenShareSourceId: string | null;
  // Per-participant volume (userId → 0-200, 100 = default)
  participantVolumes: Map<string, number>;
  setParticipantVolume: (userId: string, volume: number) => void;
  getParticipantVolume: (userId: string) => number;
  // Per-participant local mute (userId → muted?)
  participantMutes: Map<string, boolean>;
  setParticipantMute: (userId: string, muted: boolean) => void;
  // Stream widget state
  streamVolumes: Map<string, number>;       // userId → 0-200 (100 default)
  streamMutes: Map<string, boolean>;        // userId → muted?
  watchingStreams: Set<string>;             // userIds we're watching
  watchingChannels: Map<string, string>;    // userId → voice channel id the watch belongs to
  unwatchedCameras: Set<string>;           // userIds whose cameras we've opted out of
  // Sharer's LiveKit identity → watcher LiveKit identities (in-memory only).
  // Identities, not user ids: a user id differs per instance, the identity is
  // the one string every client in the room knows a participant by.
  streamWatchers: Map<string, Set<string>>;
  recordStreamWatch: (sharerIdentity: string, watcherIdentity: string, watching: boolean) => void;
  clearStreamWatchers: (sharerIdentity: string) => void;
  evictWatcher: (watcherIdentity: string) => void;
  /** Drop every watcher not among `present` (the room's participants after a full reconnect). */
  retainWatchers: (present: ReadonlySet<string>) => void;
  soundEffectVolume: number;                 // 0-200 (100 = default)
  setSoundEffectVolume: (volume: number) => void;
  messageSoundAllChannels: boolean;          // false (default) = DM + mention only; true = every channel
  setMessageSoundAllChannels: (allChannels: boolean) => void;
  pipEnabled: boolean;                       // true (default) = floating window shows while browsing other channels
  setPipEnabled: (enabled: boolean) => void;
  /** How much video of others this client receives (utils/receiveVideoMode.ts). Persisted. */
  receiveVideoMode: ReceiveVideoMode;
  setReceiveVideoMode: (mode: ReceiveVideoMode) => void;
  /** Which of their own tiles the user hides on this device. Never sent. */
  ownViewHidden: OwnViewHidden;
  setOwnViewHidden: (patch: Partial<OwnViewHidden>) => void;
  /** Keep `ownViewHidden` for the next calls. Off (default), it is cleared on leaving voice. */
  ownViewRemembered: boolean;
  setOwnViewRemembered: (remembered: boolean) => void;
  voiceJoinConfirmEnabled: boolean;          // true = a single click on a voice channel asks before joining and a double click joins at once; false (default) = every click joins
  setVoiceJoinConfirmEnabled: (enabled: boolean) => void;
  voiceJoinClickDelayMs: number;             // double-click window, VOICE_JOIN_CLICK_DELAY_{MIN,MAX}_MS, default 250
  setVoiceJoinClickDelayMs: (ms: number) => void;
  streamAttenuationEnabled: boolean;        // global toggle, default false
  streamAttenuationStrength: number;        // 0-100, default 50
  setStreamVolume: (userId: string, volume: number) => void;
  setStreamMute: (userId: string, muted: boolean) => void;
  watchStream: (userId: string, channelId?: string | null) => void;
  unwatchStream: (userId: string) => void;
  unwatchCamera: (userId: string) => void;
  rewatchCamera: (userId: string) => void;
  clearStreamVolume: (userId: string) => void;
  clearStreamMute: (userId: string) => void;
  setStreamAttenuationEnabled: (enabled: boolean) => void;
  setStreamAttenuationStrength: (strength: number) => void;
  // DM call state
  incomingCall: IncomingDmCall | null;
  outgoingCall: OutgoingDmCall | null;
  activeDmCall: ActiveDmCall | null;
  setIncomingCall: (call: IncomingDmCall | null) => void;
  setOutgoingCall: (call: OutgoingDmCall | null) => void;
  abandonOutgoingCall: (expected: OutgoingDmCall) => boolean;
  setActiveDmCall: (call: ActiveDmCall | null) => void;
  setVoiceUsers: (channelId: string, userIds: string[]) => void;
  setVoiceChannelElapsedSeconds: (channelId: string, elapsedSeconds: number | null) => void;
  addVoiceUser: (channelId: string, userId: string) => void;
  removeVoiceUser: (channelId: string, userId: string) => void;
  moveVoiceUser: (event: Extract<ServerEvent, { type: 'voice_roster_move' }>) => void;
  setCurrentVoiceChannel: (channelId: string | null) => void;
  setParticipants: (participants: ParticipantInfo[]) => void;
  setSpeakingParticipants: (ids: Set<string>) => void;
  setConnectionError: (error: string | null) => void;
  setIsLiveKitConnected: (connected: boolean) => void;
  setInputVolume: (volume: number) => void;
  setOutputVolume: (volume: number) => void;
  setInputDevice: (deviceId: string) => void;
  setOutputDevice: (deviceId: string) => void;
  setCameraDeviceId: (deviceId: string | null) => void;
  /** Back to the default for every saved device that is gone. Says which ones were. */
  pruneStaleDevices: () => Promise<{ input: boolean; output: boolean; camera: boolean }>;
  pttActive: boolean;
  setMuted: (muted: boolean) => void;
  setPttActive: (active: boolean) => void;
  toggleMic: () => void;
  toggleCamera: () => void;
  toggleScreenShare: () => void;
  toggleDeafen: () => void;
  setFocusedParticipant: (id: string | null) => void;
  setVoiceLayout: (layout: VoiceLayout) => void;
  setTileArrangement: (arrangement: Partial<TileArrangement>) => void;
  setHideNonVideoParticipants: (hide: boolean) => void;
  setScreenShareConfig: (config: Partial<ScreenShareConfig>) => void;
  setCameraConfig: (config: Partial<CameraConfig>) => void;
  setLastScreenShareSourceId: (sourceId: string | null) => void;
  noiseSuppression: boolean;
  echoCancellation: boolean;
  autoGainControl: boolean;
  rnnoiseEnabled: boolean;
  setEchoCancellation: (enabled: boolean) => void;
  setAutoGainControl: (enabled: boolean) => void;
  setRnnoiseEnabled: (enabled: boolean) => void;
  /** Voice gate: only transmit the mic while its level exceeds the threshold. */
  voiceGateEnabled: boolean;
  /** Voice gate threshold in dBFS (-100 to 0). Also the local speaking-ring threshold while enabled. */
  voiceGateThresholdDb: number;
  setVoiceGateEnabled: (enabled: boolean) => void;
  setVoiceGateThresholdDb: (thresholdDb: number) => void;
  deafenedUserIds: Set<string>;
  setUserDeafened: (userId: string, deafened: boolean) => void;
  // WebSocket-based voice user status (visible without joining LiveKit)
  voiceUserStates: Map<string, VoiceUserStatus>;
  setVoiceUserStatus: (userId: string, status: VoiceUserStatus) => void;
  clearVoiceUserStatus: (userId: string) => void;
  // Space mute/deafen state (moderator action)
  spaceMutedUserIds: Set<string>; // Stores "spaceId:userId"
  spaceDeafenedUserIds: Set<string>; // Stores "spaceId:userId"
  /** `channelId` is set for a bot seat: the restriction then belongs to that channel only. */
  setSpaceMutedUser: (spaceId: string, userId: string, muted: boolean, channelId?: string) => void;
  /** `channelId` is set for a bot seat: the restriction then belongs to that channel only. */
  setSpaceDeafenedUser: (spaceId: string, userId: string, deafened: boolean, channelId?: string) => void;
  clearSpaceVoiceStates: () => void;
  // Permission mute state (SPEAK permission revoked while in voice)
  permissionMutedUserIds: Set<string>; // Stores "spaceId:userId"
  /** `channelId` is set for a bot seat: the mute then belongs to that channel only. */
  setPermissionMutedUser: (spaceId: string, userId: string, muted: boolean, channelId?: string) => void;
  getVoiceUsers: (channelId: string) => string[];
  clearAllVoiceUsers: () => void;
  resetSession: () => void;
  leaveVoice: () => void;
  handleForceDisconnect: () => void;
  // Mic permission state — set when getUserMedia rejects with NotAllowedError
  // (most commonly in iOS PWA standalone, where the gesture-window discipline
  // is strict). Consumers (`useLiveKit` syncMic) skip publishing the mic
  // track when this is true; the user appears in voice as a connected
  // participant who can hear others but is effectively muted at the source
  // (no track ever published, server cannot un-mute remotely). UI surfaces
  // a "Grant microphone access" affordance to retry from a fresh user
  // gesture; on success the flag clears and `useLiveKit` republishes.
  micPermissionDenied: boolean;
  setMicPermissionDenied: (denied: boolean) => void;
  // Gesture-aware connect/disconnect refs — registered by AppLayout from useLiveKit()
  connectFn: VoiceConnectFn | null;
  disconnectFn: (() => Promise<void>) | null;
  setConnectFn: (fn: VoiceConnectFn | null) => void;
  setDisconnectFn: (fn: (() => Promise<void>) | null) => void;
  reset: () => void;
}

/**
 * True while this client is in a voice session that a page reload would end:
 * - a LiveKit room that is live, being joined or reconnecting;
 * - a DM call ringing in either direction. The caller is not in LiveKit until
 *   `dm_call_accepted`, and the server tears the ringing room down when the
 *   caller's socket goes away; the callee's ring prompt lives only in this
 *   store and is not replayed after a reload;
 * - an accepted DM call on its way into LiveKit (the caller between
 *   `dm_call_accepted` and the connect setting 'connecting');
 * - a lost call the client is about to rejoin by itself.
 *
 * Not a session: a space channel or DM call kept after that gave up too
 * (status 'disconnected' with a `connectionError`). The store
 * keeps them only so the UI can offer a retry, nothing is live, and a laptop
 * that slept in a call would otherwise count as in one for days.
 */
export function hasVoiceSession(
  state: Pick<VoiceState, 'voiceConnectionStatus' | 'voiceRejoinPending' | 'connectionError' | 'activeDmCall' | 'outgoingCall' | 'incomingCall'>,
): boolean {
  if (state.voiceConnectionStatus !== 'disconnected' || state.voiceRejoinPending) return true;
  if (state.outgoingCall !== null || state.incomingCall !== null) return true;
  return state.activeDmCall !== null && state.connectionError === null;
}

/**
 * Whether the client is in its LiveKit room, counting a reconnect in
 * progress: a short network reconnect is not a leave. `isLiveKitConnected` is
 * false while LiveKit reconnects; `voiceConnectionStatus` says 'reconnecting'
 * then, and turns 'disconnected' only when the reconnect gives up or the user
 * leaves.
 */
export function isInVoiceRoom(state: Pick<VoiceState, 'isLiveKitConnected' | 'voiceConnectionStatus'>): boolean {
  return state.isLiveKitConnected || state.voiceConnectionStatus === 'reconnecting';
}

/** The `ownViewHidden` part of the state once the user left voice: kept only when they asked for it. */
function ownViewAfterLeaving(state: Pick<VoiceState, 'ownViewHidden' | 'ownViewRemembered'>): Pick<VoiceState, 'ownViewHidden'> {
  return { ownViewHidden: state.ownViewRemembered ? state.ownViewHidden : NOTHING_HIDDEN };
}

export const useVoiceStore = create<VoiceState>()(
  persist(
    (set, get) => ({
      voiceUsers: new Map(),
      voiceChannelElapsedSeconds: new Map(),
      currentVoiceChannelId: null,
      isMuted: false,
      pttActive: false,
      isDeafened: false,
      isCameraOn: false,
      isScreenSharing: false,
      screenShareAudio: null,
      screenShareSdr: false,
      screenShareFpsCap: null,
      micPermissionDenied: false,
      participants: [],
      speakingParticipantIds: new Set(),
      speakingUserIds: new Set(),
      connectionError: null,
      isLiveKitConnected: false,
      voiceConnectionStatus: 'disconnected',
      voiceRejoinPending: false,
      connectionQuality: 'unknown',
      connectionQualities: new Map(),
      inputVolume: 100,
      outputVolume: 100,
      inputDeviceId: 'default',
      outputDeviceId: 'default',
      cameraDeviceId: null,
      cameraFacing: 'user',
      channelVoiceBitrateKbps: null,
      dmWaitingUntil: new Map(),
      pendingDmCancels: new Set(),
      focusedParticipantId: null,
      voiceLayout: 'grid',
      tileArrangement: EMPTY_ARRANGEMENT,
      hideNonVideoParticipants: false,
      screenShareConfig: { ...AUTO_SCREEN_SHARE_QUALITY, mode: 'gaming', shareAudio: !isElectron(), forceSdr: false },
      cameraConfig: { height: 720, fps: 30, customBitrateKbps: null },
      lastScreenShareSourceId: null,
      participantVolumes: new Map(),
      setParticipantVolume: (userId, volume) => {
        set((state) => {
          const newMap = new Map(state.participantVolumes);
          newMap.set(userId, volume);
          return { participantVolumes: newMap };
        });
      },
      getParticipantVolume: (userId) => get().participantVolumes.get(userId) ?? 100,

      participantMutes: new Map(),
      setParticipantMute: (userId, muted) => {
        set((state) => {
          const newMap = new Map(state.participantMutes);
          newMap.set(userId, muted);
          return { participantMutes: newMap };
        });
      },

      soundEffectVolume: 100,
      setSoundEffectVolume: (volume) => set({ soundEffectVolume: volume }),
      messageSoundAllChannels: false,
      setMessageSoundAllChannels: (allChannels) => set({ messageSoundAllChannels: allChannels }),
      pipEnabled: true,
      setPipEnabled: (enabled) => set({ pipEnabled: enabled }),
      receiveVideoMode: 'normal',
      setReceiveVideoMode: (mode) => set({ receiveVideoMode: mode }),
      ownViewHidden: NOTHING_HIDDEN,
      setOwnViewHidden: (patch) => set((state) => ({ ownViewHidden: { ...state.ownViewHidden, ...patch } })),
      ownViewRemembered: false,
      setOwnViewRemembered: (remembered) => set({ ownViewRemembered: remembered }),
      voiceJoinConfirmEnabled: false,
      setVoiceJoinConfirmEnabled: (enabled) => set({ voiceJoinConfirmEnabled: enabled }),
      voiceJoinClickDelayMs: VOICE_JOIN_CLICK_DELAY_DEFAULT_MS,
      setVoiceJoinClickDelayMs: (ms) => set({ voiceJoinClickDelayMs: clampVoiceJoinClickDelay(ms) }),

      // Stream widget state
      streamVolumes: new Map(),
      streamMutes: new Map(),
      watchingStreams: new Set(),
      watchingChannels: new Map(),
      unwatchedCameras: new Set(),
      streamWatchers: new Map(),
      recordStreamWatch: (sharerIdentity, watcherIdentity, watching) => {
        set((state) => {
          const newMap = new Map(state.streamWatchers);
          const existing = newMap.get(sharerIdentity);
          const next = new Set(existing ?? []);
          if (watching) next.add(watcherIdentity);
          else next.delete(watcherIdentity);
          if (next.size === 0) newMap.delete(sharerIdentity);
          else newMap.set(sharerIdentity, next);
          return { streamWatchers: newMap };
        });
      },
      clearStreamWatchers: (sharerIdentity) => {
        set((state) => {
          if (!state.streamWatchers.has(sharerIdentity)) return state;
          const newMap = new Map(state.streamWatchers);
          newMap.delete(sharerIdentity);
          return { streamWatchers: newMap };
        });
      },
      evictWatcher: (watcherIdentity) => {
        set((state) => {
          let mutated = false;
          const newMap = new Map(state.streamWatchers);
          for (const [streamerId, watchers] of newMap) {
            if (watchers.has(watcherIdentity)) {
              const next = new Set(watchers);
              next.delete(watcherIdentity);
              if (next.size === 0) newMap.delete(streamerId);
              else newMap.set(streamerId, next);
              mutated = true;
            }
          }
          return mutated ? { streamWatchers: newMap } : state;
        });
      },
      retainWatchers: (present) => {
        set((state) => {
          let mutated = false;
          const newMap = new Map<string, Set<string>>();
          for (const [streamerId, watchers] of state.streamWatchers) {
            const next = new Set([...watchers].filter((w) => present.has(w)));
            if (next.size !== watchers.size) mutated = true;
            if (next.size > 0) newMap.set(streamerId, next);
          }
          return mutated ? { streamWatchers: newMap } : state;
        });
      },
      streamAttenuationEnabled: false,
      streamAttenuationStrength: 50,

      setStreamVolume: (userId, volume) => {
        set((state) => {
          const newMap = new Map(state.streamVolumes);
          newMap.set(userId, volume);
          return { streamVolumes: newMap };
        });
      },
      setStreamMute: (userId, muted) => {
        set((state) => {
          const newMap = new Map(state.streamMutes);
          newMap.set(userId, muted);
          return { streamMutes: newMap };
        });
      },
      watchStream: (userId, channelId) => {
        set((state) => {
          const newSet = new Set(state.watchingStreams);
          newSet.add(userId);
          const newChannels = new Map(state.watchingChannels);
          // The channel defaults to the room the viewer is in: tiles only
          // render (and click) inside it. Callers watching another room pass
          // it explicitly so the watch stays bound to the right channel.
          const room = channelId ?? state.currentVoiceChannelId;
          if (room) newChannels.set(userId, room);
          else newChannels.delete(userId);
          return { watchingStreams: newSet, watchingChannels: newChannels };
        });
      },
      unwatchStream: (userId) => {
        set((state) => {
          const newSet = new Set(state.watchingStreams);
          newSet.delete(userId);
          const newChannels = new Map(state.watchingChannels);
          newChannels.delete(userId);
          return { watchingStreams: newSet, watchingChannels: newChannels };
        });
      },
      unwatchCamera: (userId) => {
        set((state) => {
          const newSet = new Set(state.unwatchedCameras);
          newSet.add(userId);
          return { unwatchedCameras: newSet };
        });
      },
      rewatchCamera: (userId) => {
        set((state) => {
          const newSet = new Set(state.unwatchedCameras);
          newSet.delete(userId);
          return { unwatchedCameras: newSet };
        });
      },
      clearStreamVolume: (userId) => {
        set((state) => {
          const newMap = new Map(state.streamVolumes);
          newMap.delete(userId);
          return { streamVolumes: newMap };
        });
      },
      clearStreamMute: (userId) => {
        set((state) => {
          const newMap = new Map(state.streamMutes);
          newMap.delete(userId);
          return { streamMutes: newMap };
        });
      },
      setStreamAttenuationEnabled: (enabled) => set({ streamAttenuationEnabled: enabled }),
      setStreamAttenuationStrength: (strength) => set({ streamAttenuationStrength: strength }),

      incomingCall: null,
      outgoingCall: null,
      activeDmCall: null,

      setIncomingCall: (call) => set({ incomingCall: call }),
      setOutgoingCall: (call) => set({ outgoingCall: call }),
      abandonOutgoingCall: (expected) => {
        const state = get();
        if (state.outgoingCall !== expected) return false;
        // A ringing call may have pre-armed capture, but not at the expense of
        // an active or connecting call. The hold is taken before resume(),
        // when LiveKit may not have reported 'connecting' in this store yet.
        if (!state.activeDmCall && !isInVoiceRoom(state) && state.voiceConnectionStatus !== 'connecting') {
          const manager = AudioManager.getInstance();
          if (!manager.hasVoiceSession()) manager.releaseInputStream();
        }
        set({ outgoingCall: null });
        return true;
      },
      setActiveDmCall: (call) => set((state) => ({
        activeDmCall: call,
        // Hanging up a DM call does not go through `leaveVoice`.
        ...(call === null && state.activeDmCall !== null && ownViewAfterLeaving(state)),
        // Tile keys belong to one room; another call starts unarranged.
        ...(call?.dmChannelId !== state.activeDmCall?.dmChannelId && { tileArrangement: EMPTY_ARRANGEMENT }),
      })),

      setVoiceUsers: (channelId, userIds) => {
        set((state) => {
          const newMap = new Map(state.voiceUsers);
          newMap.set(channelId, userIds);
          return { voiceUsers: newMap };
        });
      },

      setVoiceChannelElapsedSeconds: (channelId, elapsedSeconds) => {
        set((state) => {
          const next = new Map(state.voiceChannelElapsedSeconds);
          if (elapsedSeconds === null) {
            next.delete(channelId);
          } else if (Number.isFinite(elapsedSeconds)) {
            next.set(channelId, {
              elapsedSeconds: Math.max(0, Math.floor(elapsedSeconds)),
              observedAt: Date.now(),
            });
          }
          return { voiceChannelElapsedSeconds: next };
        });
      },

      addVoiceUser: (channelId, userId) => {
        set((state) => {
          const newMap = new Map(state.voiceUsers);
          const current = newMap.get(channelId) ?? [];
          if (!current.includes(userId)) {
            newMap.set(channelId, [...current, userId]);
          }
          return { voiceUsers: newMap };
        });
      },

      removeVoiceUser: (channelId, userId) => {
        set((state) => {
          const newMap = new Map(state.voiceUsers);
          const current = newMap.get(channelId) ?? [];
          const remaining = current.filter(id => id !== userId);
          newMap.set(channelId, remaining);
          if (remaining.length > 0) return { voiceUsers: newMap };

          const voiceChannelElapsedSeconds = new Map(state.voiceChannelElapsedSeconds);
          voiceChannelElapsedSeconds.delete(channelId);
          return { voiceUsers: newMap, voiceChannelElapsedSeconds };
        });
      },

      moveVoiceUser: ({ spaceId, oldChannelId, newChannelId, userId, channelElapsedSeconds, permissionMuted }) => set((state) => {
        const voiceUsers = new Map(state.voiceUsers);
        const remaining = (voiceUsers.get(oldChannelId) ?? []).filter((id) => id !== userId);
        const destination = voiceUsers.get(newChannelId) ?? [];
        voiceUsers.set(oldChannelId, remaining);
        voiceUsers.set(newChannelId, destination.includes(userId) ? destination : [...destination, userId]);

        const voiceChannelElapsedSeconds = new Map(state.voiceChannelElapsedSeconds);
        if (remaining.length === 0) voiceChannelElapsedSeconds.delete(oldChannelId);
        voiceChannelElapsedSeconds.set(newChannelId, { elapsedSeconds: channelElapsedSeconds, observedAt: Date.now() });

        const permissionMutedUserIds = new Set(state.permissionMutedUserIds);
        const permissionKey = voiceFlagKey(spaceId, userId);
        if (permissionMuted) permissionMutedUserIds.add(permissionKey);
        else permissionMutedUserIds.delete(permissionKey);
        const voiceUserStates = new Map(state.voiceUserStates);
        const previousStatus = voiceUserStates.get(userId);
        if (previousStatus) {
          voiceUserStates.set(userId, {
            ...previousStatus, isMuted: permissionMuted || previousStatus.isMuted, isCameraOn: false, isScreenSharing: false,
            game: undefined, // Its room belongs to the channel they were moved out of.
          });
        }
        return { voiceUsers, voiceChannelElapsedSeconds, permissionMutedUserIds, voiceUserStates };
      }),

      setCurrentVoiceChannel: (channelId) => set((state) => ({
        currentVoiceChannelId: channelId,
        activeDmCall: null, // Clear active DM call when joining a server channel
        // Tile keys belong to one room; another channel starts unarranged.
        ...(channelId !== state.currentVoiceChannelId && { tileArrangement: EMPTY_ARRANGEMENT }),
      })),

      setParticipants: (participants) => set({ participants }),
      setSpeakingParticipants: (ids) => {
        const userIds = new Set<string>();
        for (const id of ids) {
          const sep = id.indexOf(':');
          if (sep !== -1) userIds.add(id.substring(0, sep));
        }
        set({ speakingParticipantIds: ids, speakingUserIds: userIds });
      },
      setConnectionError: (error) => set({ connectionError: error }),
      setIsLiveKitConnected: (connected) => set({ isLiveKitConnected: connected }),
      setVoiceConnectionStatus: (voiceConnectionStatus) => set({ voiceConnectionStatus }),
      setConnectionQuality: (quality, identity) => set((state) => {
        if (!identity) return { connectionQuality: quality };
        const connectionQualities = new Map(state.connectionQualities);
        connectionQualities.set(identity, quality);
        return { connectionQualities };
      }),

      setInputVolume: (volume) => {
        set({ inputVolume: volume });
        AudioManager.getInstance().setInputVolume(volume);
      },
      setOutputVolume: (volume) => set({ outputVolume: volume }),
      
      setInputDevice: (deviceId) => set({ inputDeviceId: deviceId }),

      setOutputDevice: (deviceId) => set({ outputDeviceId: deviceId }),

      setCameraDeviceId: (deviceId) => set({ cameraDeviceId: deviceId }),

      pruneStaleDevices: async () => {
        const next: Partial<VoiceState> = {};
        try {
          const devs = await navigator.mediaDevices.enumerateDevices();
          // Firefox/Safari hide deviceIds pre-permission. If the enumerated set for a
          // kind has zero non-empty deviceIds, skip pruning that kind — we cannot
          // distinguish "stale" from "obscured".
          const audioInIds = new Set(
            devs.filter(d => d.kind === 'audioinput' && d.deviceId).map(d => d.deviceId)
          );
          const audioOutIds = new Set(
            devs.filter(d => d.kind === 'audiooutput' && d.deviceId).map(d => d.deviceId)
          );
          const videoInIds = new Set(
            devs.filter(d => d.kind === 'videoinput' && d.deviceId).map(d => d.deviceId)
          );

          const s = get();
          if (audioInIds.size > 0 && s.inputDeviceId !== 'default' && !audioInIds.has(s.inputDeviceId)) {
            next.inputDeviceId = 'default';
          }
          if (audioOutIds.size > 0 && s.outputDeviceId !== 'default' && !audioOutIds.has(s.outputDeviceId)) {
            next.outputDeviceId = 'default';
          }
          if (videoInIds.size > 0 && s.cameraDeviceId !== null && !videoInIds.has(s.cameraDeviceId)) {
            next.cameraDeviceId = null;
          }
          if (Object.keys(next).length) set(next);
        } catch {
          // enumerateDevices unavailable (no MediaDevices API or permission policy denial) — skip
        }
        return { input: 'inputDeviceId' in next, output: 'outputDeviceId' in next, camera: 'cameraDeviceId' in next };
      },

      setMuted: (muted: boolean) => set({ isMuted: muted }),
      setPttActive: (active: boolean) => set({ pttActive: active }),

      toggleMic: () => set((state) => {
        // User intent toggle — effective state (intent || serverEnforcement) is
        // computed at broadcast/hardware time, so the mic stays off while server-muted
        // even if the user toggles isMuted to false.
        if (state.isMuted && state.isDeafened) {
          // Unmuting while deafened → clear both (Discord behavior)
          return { isMuted: false, isDeafened: false };
        }
        return { isMuted: !state.isMuted };
      }),
      toggleDeafen: () => set((state) => {
        // User intent toggle — same decoupled model as toggleMic.
        if (state.isDeafened) {
          // Undeafening → clear both
          return { isMuted: false, isDeafened: false };
        }
        // Deafening → set both
        return { isMuted: true, isDeafened: true };
      }),
      toggleCamera: () => set((state) => ({ isCameraOn: !state.isCameraOn })),
      toggleScreenShare: () => set((state) => ({ isScreenSharing: !state.isScreenSharing, screenShareSdr: state.isScreenSharing ? false : state.screenShareSdr })),

      setFocusedParticipant: (id) => set({ focusedParticipantId: id }),
      setVoiceLayout: (layout) => set({ voiceLayout: layout }),
      setTileArrangement: (arrangement) => set((state) => ({
        tileArrangement: { ...state.tileArrangement, ...arrangement },
      })),
      setHideNonVideoParticipants: (hide) => set({ hideNonVideoParticipants: hide }),
      setLastScreenShareSourceId: (sourceId) => set({ lastScreenShareSourceId: sourceId }),
      setScreenShareConfig: (config) => set((state) => ({
        screenShareConfig: { ...state.screenShareConfig, ...config },
      })),
      setCameraConfig: (config) => set((state) => ({
        cameraConfig: { ...state.cameraConfig, ...config },
      })),
      noiseSuppression: true,
      echoCancellation: true,
      autoGainControl: true,
      rnnoiseEnabled: true,
      setEchoCancellation: (enabled) => set({ echoCancellation: enabled }),
      setAutoGainControl: (enabled) => set({ autoGainControl: enabled }),
      setRnnoiseEnabled: (enabled) => set({ rnnoiseEnabled: enabled }),
      voiceGateEnabled: false,
      voiceGateThresholdDb: VOICE_GATE_DEFAULT_THRESHOLD_DB,
      setVoiceGateEnabled: (enabled) => set({ voiceGateEnabled: enabled }),
      setVoiceGateThresholdDb: (thresholdDb) => set({ voiceGateThresholdDb: clampThresholdDb(thresholdDb) }),
      deafenedUserIds: new Set(),
      setUserDeafened: (userId, deafened) => {
        set((state) => {
          const newSet = new Set(state.deafenedUserIds);
          if (deafened) newSet.add(userId); else newSet.delete(userId);
          return { deafenedUserIds: newSet };
        });
      },

      voiceUserStates: new Map(),
      setVoiceUserStatus: (userId, { isMuted, isDeafened, isCameraOn, isScreenSharing, game }) => {
        set((state) => {
          const newMap = new Map(state.voiceUserStates);
          newMap.set(userId, { isMuted, isDeafened, isCameraOn, isScreenSharing, ...(game ? { game } : {}) });
          return { voiceUserStates: newMap };
        });
      },
      clearVoiceUserStatus: (userId) => {
        set((state) => {
          const newMap = new Map(state.voiceUserStates);
          newMap.delete(userId);
          return { voiceUserStates: newMap };
        });
      },

      spaceMutedUserIds: new Set(),
      spaceDeafenedUserIds: new Set(),
      setSpaceMutedUser: (spaceId, userId, muted, channelId) => {
        set((state) => {
          const newSet = new Set(state.spaceMutedUserIds);
          const key = voiceFlagKey(spaceId, userId, channelId);
          if (muted) newSet.add(key); else newSet.delete(key);
          return { spaceMutedUserIds: newSet };
        });
      },
      setSpaceDeafenedUser: (spaceId, userId, deafened, channelId) => {
        set((state) => {
          const newSet = new Set(state.spaceDeafenedUserIds);
          const key = voiceFlagKey(spaceId, userId, channelId);
          if (deafened) newSet.add(key); else newSet.delete(key);
          return { spaceDeafenedUserIds: newSet };
        });
      },
      clearSpaceVoiceStates: () => set({ spaceMutedUserIds: new Set(), spaceDeafenedUserIds: new Set(), permissionMutedUserIds: new Set() }),

      permissionMutedUserIds: new Set(),
      setPermissionMutedUser: (spaceId, userId, muted, channelId) => {
        set((state) => {
          const newSet = new Set(state.permissionMutedUserIds);
          const key = voiceFlagKey(spaceId, userId, channelId);
          if (muted) newSet.add(key); else newSet.delete(key);
          return { permissionMutedUserIds: newSet };
        });
      },

      getVoiceUsers: (channelId) => get().voiceUsers.get(channelId) ?? [],

      clearAllVoiceUsers: () => set({
        voiceUsers: new Map(),
        voiceChannelElapsedSeconds: new Map(),
        voiceUserStates: new Map(),
      }),

      resetSession: () => {
        void get().disconnectFn?.().catch(error => console.warn('[voice] Session disconnect failed:', error));
        set({
          ...ownViewAfterLeaving(get()),
        // Connection state
        voiceUsers: new Map(),
        voiceChannelElapsedSeconds: new Map(),
        voiceUserStates: new Map(),
        currentVoiceChannelId: null,
        participants: [],
        speakingParticipantIds: new Set(),
        speakingUserIds: new Set(),
        connectionError: null,
        isLiveKitConnected: false,
        voiceConnectionStatus: 'disconnected',
        connectionQuality: 'unknown',
        connectionQualities: new Map(),
        focusedParticipantId: null,
        tileArrangement: EMPTY_ARRANGEMENT,
        // Call state
        pendingDmCancels: new Set(),
        incomingCall: null,
        outgoingCall: null,
        activeDmCall: null,
        // Per-session media state
        isCameraOn: false,
        isScreenSharing: false,
        screenShareSdr: false,
        deafenedUserIds: new Set(),
        streamVolumes: new Map(),
        streamMutes: new Map(),
        watchingStreams: new Set(),
        watchingChannels: new Map(),
        unwatchedCameras: new Set(),
        streamWatchers: new Map(),
        // Space-enforced restrictions
        spaceMutedUserIds: new Set(),
        spaceDeafenedUserIds: new Set(),
        permissionMutedUserIds: new Set(),
        // Mic permission gate
        micPermissionDenied: false,
        });
      },

      // Leave voice without wiping the voiceUsers map (so sidebar still shows others)
      leaveVoice: () => {
        const channelId = get().currentVoiceChannelId;
        const myId = useAuthStore.getState().user?.id;

        set((state) => {
          // Optimistic: immediately remove self from the channel's voice users
          let voiceUsers = state.voiceUsers;
          let voiceChannelElapsedSeconds = state.voiceChannelElapsedSeconds;
          let permissionMutedUserIds = state.permissionMutedUserIds;
          if (channelId && myId) {
            const remaining = (state.voiceUsers.get(channelId) ?? []).filter(id => id !== myId);
            voiceUsers = new Map(state.voiceUsers);
            voiceUsers.set(channelId, remaining);
            if (remaining.length === 0) {
              voiceChannelElapsedSeconds = new Map(state.voiceChannelElapsedSeconds);
              voiceChannelElapsedSeconds.delete(channelId);
            }
          }
          if (myId) {
            const suffix = `:${myId}`;
            for (const key of state.permissionMutedUserIds) {
              if (key.endsWith(suffix)) {
                if (permissionMutedUserIds === state.permissionMutedUserIds) {
                  permissionMutedUserIds = new Set(state.permissionMutedUserIds);
                }
                permissionMutedUserIds.delete(key);
              }
            }
          }

          return {
            currentVoiceChannelId: null,
            isCameraOn: false,
            isScreenSharing: false,
            screenShareSdr: false,
            participants: [],
            speakingParticipantIds: new Set(),
            speakingUserIds: new Set(),
            connectionError: null,
            isLiveKitConnected: false,
            voiceConnectionStatus: 'disconnected',
            connectionQuality: 'unknown',
            connectionQualities: new Map(),
            focusedParticipantId: null,
            tileArrangement: EMPTY_ARRANGEMENT,
            activeDmCall: null,
            outgoingCall: null,
            deafenedUserIds: new Set(),
            participantMutes: new Map(),
            streamVolumes: new Map(),
            streamMutes: new Map(),
            watchingStreams: new Set(),
            watchingChannels: new Map(),
            unwatchedCameras: new Set(),
            streamWatchers: new Map(),
            voiceUsers,
            voiceChannelElapsedSeconds,
            permissionMutedUserIds,
            ...ownViewAfterLeaving(state),
            // Reset mic permission flag on leave so the next join attempts a
            // fresh getUserMedia (the user may have granted permission via
            // OS settings while disconnected).
            micPermissionDenied: false,
          };
        });
      },

      // Gesture-aware connect/disconnect refs — set by AppLayout, read by click handlers
      connectFn: null,
      disconnectFn: null,
      setConnectFn: (fn) => set({ connectFn: fn }),
      setDisconnectFn: (fn) => set({ disconnectFn: fn }),

      // Mic permission state setter — see interface comment.
      setMicPermissionDenied: (denied) => set({ micPermissionDenied: denied }),

      // Force disconnect: clear local connection state but do NOT touch voiceUsers.
      // Used for involuntary disconnects (identity collision, server shutdown, etc.)
      // where the server is the authority on who's actually in voice.
      handleForceDisconnect: () => {
        const myId = useAuthStore.getState().user?.id;
        set((state) => {
          let permissionMutedUserIds = state.permissionMutedUserIds;
          if (myId) {
            const suffix = `:${myId}`;
            for (const key of state.permissionMutedUserIds) {
              if (key.endsWith(suffix)) {
                if (permissionMutedUserIds === state.permissionMutedUserIds) {
                  permissionMutedUserIds = new Set(state.permissionMutedUserIds);
                }
                permissionMutedUserIds.delete(key);
              }
            }
          }
          return {
            ...ownViewAfterLeaving(state),
            currentVoiceChannelId: null,
            isCameraOn: false,
            isScreenSharing: false,
            screenShareSdr: false,
            participants: [],
            speakingParticipantIds: new Set(),
            speakingUserIds: new Set(),
            connectionError: null,
            isLiveKitConnected: false,
            voiceConnectionStatus: 'disconnected',
            connectionQuality: 'unknown',
            connectionQualities: new Map(),
            focusedParticipantId: null,
            tileArrangement: EMPTY_ARRANGEMENT,
            activeDmCall: null,
            outgoingCall: null,
            deafenedUserIds: new Set(),
            participantMutes: new Map(),
            streamVolumes: new Map(),
            streamMutes: new Map(),
            watchingStreams: new Set(),
            watchingChannels: new Map(),
            unwatchedCameras: new Set(),
            streamWatchers: new Map(),
            permissionMutedUserIds,
            micPermissionDenied: false,
          };
        });
      },

      reset: () => set({
        voiceUsers: new Map(),
        voiceChannelElapsedSeconds: new Map(),
        currentVoiceChannelId: null,
        isMuted: false,
        isDeafened: false,
        isCameraOn: false,
        isScreenSharing: false,
        screenShareSdr: false,
        participants: [],
        speakingParticipantIds: new Set(),
        speakingUserIds: new Set(),
        connectionError: null,
        isLiveKitConnected: false,
        voiceConnectionStatus: 'disconnected',
        connectionQuality: 'unknown',
        connectionQualities: new Map(),
        inputVolume: 100,
        outputVolume: 100,
        inputDeviceId: 'default',
        outputDeviceId: 'default',
        cameraDeviceId: null,
        cameraFacing: 'user',
        channelVoiceBitrateKbps: null,
        dmWaitingUntil: new Map(),
        pendingDmCancels: new Set(),
        focusedParticipantId: null,
        tileArrangement: EMPTY_ARRANGEMENT,
        participantVolumes: new Map(),
        participantMutes: new Map(),
        incomingCall: null,
        outgoingCall: null,
        activeDmCall: null,
        deafenedUserIds: new Set(),
        voiceUserStates: new Map(),
        streamVolumes: new Map(),
        streamMutes: new Map(),
        watchingStreams: new Set(),
        watchingChannels: new Map(),
        unwatchedCameras: new Set(),
        streamWatchers: new Map(),
        spaceMutedUserIds: new Set(),
        spaceDeafenedUserIds: new Set(),
        permissionMutedUserIds: new Set(),
        ownViewHidden: NOTHING_HIDDEN,
        ownViewRemembered: false,
        micPermissionDenied: false,
      }),
    }),
    {
      name: 'backspace-voice-settings',
      version: 18,
      migrate: (persistedState: any, version: number) => {
        if (version === 0) {
          persistedState.streamAttenuationEnabled = false;
        }
        if (version < 2) {
          persistedState.echoCancellation = true;
          persistedState.autoGainControl = false;
        }
        if (version < 4) {
          persistedState.rnnoiseEnabled = true;
          persistedState.noiseSuppression = true;
        }
        if (version < 5) {
          const vq = persistedState.videoQuality as string | undefined;
          let height: 1080 | 720 | 540 = 720;
          let fps: 60 | 45 | 30 = 60;
          if (vq) {
            if (vq.startsWith('1080')) height = 1080;
            else if (vq.startsWith('540') || vq.startsWith('360')) height = 540;
            fps = vq.endsWith('60') ? 60 : 30;
          }
          persistedState.screenShareConfig = { height, fps, mode: 'gaming' };
          delete persistedState.videoQuality;
        }
        if (version < 6) {
          if (persistedState.screenShareConfig) {
            persistedState.screenShareConfig.customBitrateKbps = null;
          }
        }
        if (version < 7) {
          // No data migration needed — Sets will be populated from server on next connect
        }
        if (version < 8) {
          persistedState.soundEffectVolume = 100;
        }
        if (version < 9) {
          delete persistedState.currentVoiceChannelId;
        }
        if (version < 10) {
          if (persistedState.screenShareConfig) {
            persistedState.screenShareConfig.shareAudio = true;
          }
        }
        if (version < 11) {
          if (persistedState.screenShareConfig) {
            persistedState.screenShareConfig.shareAudio = !isElectron();
          }
        }
        if (version < 12) {
          // Validate screenShareConfig.height after type widening
          const cfg = persistedState.screenShareConfig;
          if (cfg && typeof cfg.height !== 'number' && cfg.height !== 'native') {
            cfg.height = 1080;
          }
        }
        if (version < 13) {
          if (persistedState.screenShareConfig) {
            delete persistedState.screenShareConfig.codec;
          }
        }
        if (version < 14) {
          // Guard like every other screenShareConfig migration: creating the
          // object here would hand `merge` a partial config, and its shallow
          // spread replaces the defaults wholesale rather than filling them in.
          if (persistedState.screenShareConfig) {
            persistedState.screenShareConfig.codec = 'vp9';
          }
        }
        if (version < 15 && persistedState.screenShareConfig) {
          persistedState.screenShareConfig.forceSdr = persistedState.screenShareConfig.forceSdr === true;
        }
        if (version < 16 && persistedState.screenShareConfig?.codec !== undefined) {
          persistedState.screenShareConfig.codec = normalizeScreenShareCodec(persistedState.screenShareConfig.codec);
        }
        if (version < 17) {
          persistedState.cameraConfig = { height: 720, fps: 30, customBitrateKbps: null };
        }
        return persistedState;
      },
      storage: createJSONStorage(() => localStorage),
      // Only persist these keys. Maps and Sets are complex to serialize.
      // noiseSuppression is intentionally excluded — always true internally,
      // managed automatically by AudioManager based on RNNoise state.
      partialize: (state) => ({
        isMuted: state.isMuted,
        isDeafened: state.isDeafened,
        inputVolume: state.inputVolume,
        outputVolume: state.outputVolume,
        inputDeviceId: state.inputDeviceId,
        outputDeviceId: state.outputDeviceId,
        cameraDeviceId: state.cameraDeviceId,
        cameraFacing: state.cameraFacing,
        screenShareConfig: state.screenShareConfig,
        cameraConfig: state.cameraConfig,
        hideNonVideoParticipants: state.hideNonVideoParticipants,
        lastScreenShareSourceId: state.lastScreenShareSourceId,
        echoCancellation: state.echoCancellation,
        autoGainControl: state.autoGainControl,
        rnnoiseEnabled: state.rnnoiseEnabled,
        voiceGateEnabled: state.voiceGateEnabled,
        voiceGateThresholdDb: state.voiceGateThresholdDb,
        soundEffectVolume: state.soundEffectVolume,
        messageSoundAllChannels: state.messageSoundAllChannels,
        pipEnabled: state.pipEnabled,
        receiveVideoMode: state.receiveVideoMode,
        voiceLayout: state.voiceLayout,
        ownViewHidden: state.ownViewRemembered ? state.ownViewHidden : NOTHING_HIDDEN,
        ownViewRemembered: state.ownViewRemembered,
        voiceJoinConfirmEnabled: state.voiceJoinConfirmEnabled,
        voiceJoinClickDelayMs: state.voiceJoinClickDelayMs,
        streamAttenuationEnabled: state.streamAttenuationEnabled,
        streamAttenuationStrength: state.streamAttenuationStrength,
        // Per-user preferences (Map → plain object for JSON)
        participantVolumes: Object.fromEntries(state.participantVolumes),
        participantMutes: Object.fromEntries(state.participantMutes),
      }),
      merge: (persistedState: any, currentState: VoiceState) => {
        const merged = { ...currentState, ...persistedState };
        merged.hideNonVideoParticipants = persistedState?.hideNonVideoParticipants === true;
        merged.receiveVideoMode = normalizeReceiveVideoMode(persistedState?.receiveVideoMode);
        // Old/partial settings keep the new defaults; invalid codec values must
        // not bypass capability checks even when the stored version is current.
        merged.screenShareConfig = {
          ...currentState.screenShareConfig,
          ...persistedState?.screenShareConfig,
          codec: normalizeScreenShareCodec(persistedState?.screenShareConfig?.codec ?? currentState.screenShareConfig.codec),
        };
        // Reconstruct non-persisted Sets/Maps to their defaults
        merged.spaceMutedUserIds = currentState.spaceMutedUserIds;
        merged.spaceDeafenedUserIds = currentState.spaceDeafenedUserIds;
        merged.permissionMutedUserIds = currentState.permissionMutedUserIds;
        merged.voiceUsers = currentState.voiceUsers;
        merged.voiceChannelElapsedSeconds = currentState.voiceChannelElapsedSeconds;
        merged.participants = currentState.participants;
        merged.speakingParticipantIds = currentState.speakingParticipantIds;
        merged.speakingUserIds = currentState.speakingUserIds;
        merged.deafenedUserIds = currentState.deafenedUserIds;
        merged.voiceUserStates = currentState.voiceUserStates;
        merged.connectionQualities = currentState.connectionQualities;
        merged.participantVolumes = persistedState?.participantVolumes
          ? new Map(Object.entries(persistedState.participantVolumes))
          : currentState.participantVolumes;
        merged.participantMutes = persistedState?.participantMutes
          ? new Map(Object.entries(persistedState.participantMutes))
          : currentState.participantMutes;
        merged.streamVolumes = currentState.streamVolumes;
        merged.streamMutes = currentState.streamMutes;
        merged.watchingStreams = currentState.watchingStreams;
        merged.watchingChannels = currentState.watchingChannels;
        merged.unwatchedCameras = currentState.unwatchedCameras;
        // Absent before the voice gate existed; a hand-edited value is clamped.
        merged.voiceGateEnabled = persistedState?.voiceGateEnabled === true;
        merged.voiceGateThresholdDb = typeof persistedState?.voiceGateThresholdDb === 'number'
          ? clampThresholdDb(persistedState.voiceGateThresholdDb)
          : currentState.voiceGateThresholdDb;
        // Hand-edited or corrupted storage must not yield a click window the
        // settings slider cannot represent.
        merged.voiceJoinConfirmEnabled = typeof persistedState?.voiceJoinConfirmEnabled === 'boolean'
          ? persistedState.voiceJoinConfirmEnabled
          : currentState.voiceJoinConfirmEnabled;
        merged.voiceJoinClickDelayMs = persistedState?.voiceJoinClickDelayMs === undefined
          ? currentState.voiceJoinClickDelayMs
          : clampVoiceJoinClickDelay(persistedState.voiceJoinClickDelayMs);
        return merged;
      },
    }
  )
);
