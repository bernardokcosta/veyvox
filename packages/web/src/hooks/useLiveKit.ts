import { useState, useCallback, useRef, useEffect } from 'react';
import { recordDiagnostic } from '../utils/diagnostics';
import { recordVoiceFailure, type VoiceFailure } from '../utils/voiceDiagnostics';
import { isMissingDeviceError, mediaErrorName } from '../utils/mediaErrors';
import i18n from '../i18n';
import {
  Room,
  RoomEvent,
  Track,
  Participant,
  RemoteParticipant,
  RemoteTrackPublication,
  RemoteAudioTrack,
  ConnectionState,
  ConnectionQuality,
  DataPacket_Kind,
  LocalAudioTrack,
  LocalTrackPublication,
  DisconnectReason,
  TrackEvent,
} from 'livekit-client';
import { api, HttpError } from '../api/client';
import { useSpaceStore } from '../stores/spaceStore';
import { getStreamingLimits, useSettingsStore } from '../stores/settingsStore';
import { wsSend } from './useWebSocket';
import { useVoiceStore, type VoiceConnectionQuality, type VoiceConnectFn, type VoiceConnectOptions } from '../stores/voiceStore';
import { useAuthStore } from '../stores/authStore';
import { useUIStore } from '../stores/uiStore';
import type { User } from '@veyvox/shared';
import { broadcastVoiceStatus, clearSpaceVoiceForDmCall } from '../utils/voice';
import { isAfkVoiceChannel } from '../utils/afkMove';
import { isVoiceFlagIn } from '../utils/permissionMute';
import { consumeIntentionalCameraOff, markIntentionalCameraOff } from '../utils/voiceActions';
import { republishMicrophone, silenceWhileReconnecting } from '../utils/micPublish';
import { parseIdentity } from '../utils/liveKitIdentity';
import { dispatchGameData, isGameTopic } from '../utils/gameDataBus';
import { gamePerfEnabled, sharedNow } from '../utils/gamePerf';
import { applyReceivePolicy, subscribeIfWanted } from '../utils/receivePolicy';
import { cancelVoiceAutoRejoin, startVoiceAutoRejoin } from '../utils/voiceAutoRejoin';
import { AudioManager } from '../audio/AudioManager';
import { SpeakingDetector } from '../audio/SpeakingDetector';
import { resolveVoiceGateConfig } from '../audio/voiceGate';
import {
  buildScreenShareOptions,
  applyOverdrive,
  scheduleScreenShareOverdrive,
  republishScreenShare,
  needsScreenShareRepublish,
  handleScreenShareUnpublished,
  handleScreenShareAudioUnpublished,
  settleScreenShareAfterReconnect,
  resolveNativeOverdrive,
  effectiveScreenShareConfig,
  syncScreenShareAudio,
  disposeActiveScreenShareCapture,
} from '../utils/screenShare';
import { configureSdrScreenCapture } from '../utils/sdrScreenCapture';
import { startScreenShareGovernor } from '../utils/screenShareGovernor';
import { encodeStreamWatch, parseShareSignal, parseStreamWatch, streamWatchFor, streamWatchKey } from '../utils/streamWatchProtocol';
import { StreamRepublishTracker } from '../utils/streamRepublish';
import { StreamResumeMemory, type RememberedStream } from '../utils/streamResume';
import { getMediaStreamTrack, preferFullScreenShareLayer } from '../utils/livekitInternals';
import { deactivate as deactivateHwOverdrive } from '../utils/hwOverdrive';
import { applyMicBitrate, audioPresetForKbps } from '../utils/voiceQuality';
import { buildCameraOptions, requestCameraQuality } from '../utils/camera';
import { isAndroidWebView } from '../platform/androidScreenShare';
import { openCameraPreview, usesCameraFacing } from '../utils/cameraSource';
import { NOTHING_HIDDEN, type OwnViewHidden } from '../utils/ownView';

let _activeRoom: Room | null = null;
/**
 * The republish state of each room's remote sharers. Keyed by the room so a
 * handler, a timer or `updateParticipants` always reaches the tracker of the
 * room it belongs to, never the one that happens to be current.
 */
const _republishTrackers = new WeakMap<Room, StreamRepublishTracker>();
/** The shares each room's viewer may watch again after a full reconnect (`StreamResumeMemory`). */
const _resumeMemories = new WeakMap<Room, StreamResumeMemory>();

/** Rooms whose first unreadable data message was reported. A misbehaving peer sends them endlessly. */
const _reportedInvalidData = new WeakSet<Room>();

/** Forget a room's per-sharer stream state: the room is being left. */
function clearRoomStreamState(room: Room): void {
  _republishTrackers.get(room)?.clear();
  _resumeMemories.get(room)?.clear();
}
/**
 * Serialises screen-share / camera track updates.
 *
 * `republishScreenShare` clears the published-codec marker before it awaits the
 * swap. A second effect run landing inside that window reads no codec, decides
 * nothing changed, and skips the republish — so toggling the codec pill twice
 * quickly leaves what is actually published disagreeing with the UI until some
 * later config change happens to correct it. Chaining the runs keeps every read
 * of that marker outside the window where it is being rewritten.
 */
let _activeTrackUpdate: Promise<void> = Promise.resolve();

function toVoiceConnectionQuality(quality: ConnectionQuality): VoiceConnectionQuality {
  switch (quality) {
    case ConnectionQuality.Excellent: return 'excellent';
    case ConnectionQuality.Good: return 'good';
    case ConnectionQuality.Poor: return 'poor';
    case ConnectionQuality.Lost: return 'lost';
    case ConnectionQuality.Unknown: return 'unknown';
    default: return 'unknown';
  }
}

export function getActiveRoom(): Room | null {
  return _activeRoom;
}

export interface ParticipantInfo {
  identity: string;
  userId: string;
  username: string;
  isMuted: boolean;
  isDeafened: boolean;
  isCameraOn: boolean;
  isScreenSharing: boolean;
  isLocal: boolean;
  audioTrack: MediaStreamTrack | null;
  videoTrack: MediaStreamTrack | null;
  screenTrack: MediaStreamTrack | null;
  screenAudioTrack: MediaStreamTrack | null;
  lkVideoTrack: Track | null;   // LiveKit Track for attach/detach (adaptive stream)
  lkScreenTrack: Track | null;  // LiveKit Track for attach/detach (adaptive stream)
  cachedUser: User | null;   // Hydrated User from member lookup, carried forward across space switches
}

export interface UserTile {
  kind: 'user';
  key: string;                        // participant.identity
  participant: ParticipantInfo;
  videoTrack: MediaStreamTrack | null; // camera only
  audioTrack: MediaStreamTrack | null; // mic
  lkVideoTrack: Track | null;         // LiveKit Track for attach/detach
}

export interface StreamTile {
  kind: 'stream';
  key: string;                        // `${identity}:stream`
  participant: ParticipantInfo;
  screenTrack: MediaStreamTrack | null;
  screenAudioTrack: MediaStreamTrack | null;
  lkScreenTrack: Track | null;        // LiveKit Track for attach/detach
  /**
   * The participant has no tile of their own: the stream tile stands for
   * them and carries their voice state (speaking ring, mute/deafen badges,
   * participant context menu). True while sharing with the camera off.
   */
  representsParticipant: boolean;
}

export type GridTile = UserTile | StreamTile;

/**
 * One tile per participant, plus one per screen share. A participant who
 * shares with the camera off gets a single tile: their stream tile takes the
 * place of their own (`representsParticipant`). With the camera on they get
 * both, camera then stream. The camera test is `isCameraOn`, not a live
 * video track, so the count does not flap while a camera subscribes, and a
 * camera the viewer chose not to watch keeps its tile (and with it the
 * "Watch camera" menu item).
 *
 * `hidden` leaves out the user's own tiles they hid. With their share hidden
 * they get their own tile back, and with their own tile hidden the share is a
 * plain stream tile that stands for nobody.
 */
export function deriveGridTiles(participants: ParticipantInfo[], hidden: OwnViewHidden = NOTHING_HIDDEN): GridTile[] {
  const tiles: GridTile[] = [];
  for (const p of participants) {
    const showsParticipant = !(p.isLocal && hidden.tile);
    const showsStream = p.isScreenSharing && !(p.isLocal && hidden.screen);
    const streamStandsForParticipant = showsParticipant && showsStream && !p.isCameraOn;
    if (showsParticipant && !streamStandsForParticipant) {
      const hasLiveVideo = p.isCameraOn && p.videoTrack?.readyState === 'live';
      tiles.push({
        kind: 'user',
        key: p.identity,
        participant: p,
        videoTrack: hasLiveVideo ? p.videoTrack : null,
        audioTrack: p.audioTrack,
        lkVideoTrack: hasLiveVideo ? p.lkVideoTrack : null,
      });
    }
    if (showsStream) {
      tiles.push({
        kind: 'stream',
        key: `${p.identity}:stream`,
        participant: p,
        screenTrack: p.screenTrack,
        screenAudioTrack: p.screenAudioTrack,
        lkScreenTrack: p.lkScreenTrack,
        representsParticipant: streamStandsForParticipant,
      });
    }
  }
  return tiles;
}

/**
 * The tile `focusedId` designates. A participant's own key also resolves to
 * the stream tile that stands for them, so a focused participant who starts
 * sharing with the camera off stays focused.
 */
export function findFocusedTile<T extends GridTile | { kind: 'game-room' | 'game-stage'; key: string }>(
  tiles: readonly T[],
  focusedId: string | null,
): T | null {
  if (!focusedId) return null;
  return tiles.find((t) => t.key === focusedId)
    ?? tiles.find((t) => t.kind === 'stream' && t.representsParticipant && t.participant.identity === focusedId)
    ?? null;
}

/**
 * Start or stop receiving a share. Record the watch in the store first:
 * `subscribeIfWanted` reads it, and leaves the video out in Audio only.
 */
export function setStreamSubscription(room: Room | null, targetIdentity: string, subscribed: boolean) {
  if (!room) return;
  const rp = room.remoteParticipants.get(targetIdentity);
  if (!rp) return;
  rp.trackPublications.forEach((pub) => {
    if (pub.source === Track.Source.ScreenShare || pub.source === Track.Source.ScreenShareAudio) {
      if (subscribed) subscribeIfWanted(pub as RemoteTrackPublication, targetIdentity);
      else (pub as RemoteTrackPublication).setSubscribed(false);
    }
  });
}

/** As `setStreamSubscription`, for a camera: the store holds who is unwatched. */
export function setCameraSubscription(room: Room | null, targetIdentity: string, subscribed: boolean) {
  if (!room) return;
  const rp = room.remoteParticipants.get(targetIdentity);
  if (!rp) return;
  rp.trackPublications.forEach((pub) => {
    if (pub.source === Track.Source.Camera) {
      if (subscribed) subscribeIfWanted(pub as RemoteTrackPublication, targetIdentity);
      else (pub as RemoteTrackPublication).setSubscribed(false);
    }
  });
}

export { parseIdentity };

/**
 * A remote screen share ended. When this viewer was watching it, the share is
 * remembered for a while with its volume and mute (`StreamResumeMemory`), in
 * case a full reconnect ended it.
 */
function rememberWatchedShare(memory: StreamResumeMemory, identity: string): void {
  const userId = parseIdentity(identity).userId;
  const state = useVoiceStore.getState();
  if (!state.watchingStreams.has(userId)) return;
  memory.rememberEnded(identity, { volume: state.streamVolumes.get(userId), muted: state.streamMutes.get(userId) });
}

/**
 * Watch a remembered share again once it is published: the watch, its volume
 * and mute, the subscription, and the `stream_watch` ping that puts this
 * viewer back in the sharer's watcher set (a full reconnect on either side
 * dropped it there). No cue plays here: nobody clicked anything.
 */
function resumeRemoteStream(room: Room, identity: string, stream: RememberedStream): void {
  const userId = parseIdentity(identity).userId;
  const state = useVoiceStore.getState();
  state.watchStream(userId);
  if (stream.volume !== undefined) state.setStreamVolume(userId, stream.volume);
  if (stream.muted !== undefined) state.setStreamMute(userId, stream.muted);
  setStreamSubscription(room, identity, true);
  room.localParticipant
    .publishData(encodeStreamWatch(streamWatchFor({ userId, identity }, true)), { reliable: true })
    .catch((err: unknown) => console.warn('[LiveKit] Could not tell the sharer the watch resumed:', err));
}

/** Resume the remembered share of `identity` when it is published now. */
function resumeIfPublished(room: Room, memory: StreamResumeMemory, identity: string): void {
  const participant = room.remoteParticipants.get(identity);
  if (!participant) return;
  const published = [...participant.trackPublications.values()].some((pub) => pub.source === Track.Source.ScreenShare);
  if (!published) return;
  const stream = memory.takeOnPublication(identity);
  if (stream) resumeRemoteStream(room, identity, stream);
}

/** A remote screen share ended: drop the watch and the per-stream audio settings. */
function endRemoteStream(identity: string): void {
  const userId = parseIdentity(identity).userId;
  const state = useVoiceStore.getState();
  state.unwatchStream(userId);
  state.clearStreamVolume(userId);
  state.clearStreamMute(userId);
}

let _connectGeneration = 0;

/** Null-safe Room.disconnect() wrapper — lets the SDK tear down its own internals cleanly. */
function destroyRoom(room: Room | null): Promise<void> | void {
  if (!room) return;
  disposeActiveScreenShareCapture(room);
  return room.disconnect();
}

/** The server refused the call itself: signed out, no access, or no such channel. Trying again changes nothing. */
function isCallRefused(error: unknown): boolean {
  return error instanceof HttpError && (error.status === 401 || error.status === 403 || error.status === 404);
}

export function useLiveKit() {
  const [room, setRoom] = useState<Room | null>(null);
  const [isConnected, setIsConnected] = useState(false);
  const [isConnecting, setIsConnecting] = useState(false);
  const [connectionState, setConnectionState] = useState<ConnectionState>(ConnectionState.Disconnected);
  const [connectedChannelId, setConnectedChannelId] = useState<string | null>(null);
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const roomRef = useRef<Room | null>(null);
  const connectedChannelRef = useRef<string | null>(null);
  const switchCameraGenRef = useRef(0);
  /** `connect`, for the room handlers it creates to start a rejoin with. */
  const connectRef = useRef<VoiceConnectFn>(async () => {});
  
  const isMuted = useVoiceStore((s) => s.isMuted);
  const isDeafened = useVoiceStore((s) => s.isDeafened);
  const isCameraOn = useVoiceStore((s) => s.isCameraOn);
  const isScreenSharing = useVoiceStore((s) => s.isScreenSharing);
  const screenShareConfig = useVoiceStore((s) => s.screenShareConfig);
  // The quality the admin set on the channel this client is in. It changes
  // while connected when an admin edits the channel (channel_updated).
  const channelVoiceBitrateKbps = useVoiceStore((s) => s.channelVoiceBitrateKbps);
  // The host's limits shape the effective config, so a document that arrives
  // after the share started must reach the running encoder too.
  const screenShareFpsCap = useVoiceStore((s) => s.screenShareFpsCap);
  const streamingLimits = useSettingsStore(state => state.streamingLimits);
  const voiceUserStates = useVoiceStore((s) => s.voiceUserStates);
  const spaceMutedUserIds = useVoiceStore((s) => s.spaceMutedUserIds);
  const spaceDeafenedUserIds = useVoiceStore((s) => s.spaceDeafenedUserIds);
  const permissionMutedUserIds = useVoiceStore((s) => s.permissionMutedUserIds);
  const currentVoiceChannelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const afk = useSpaceStore((s) => isAfkVoiceChannel(s.spaces, currentVoiceChannelId));
  const inputVolume = useVoiceStore((s) => s.inputVolume);
  const inputDeviceId = useVoiceStore((s) => s.inputDeviceId);
  const cameraDeviceId = useVoiceStore((s) => s.cameraDeviceId);
  const cameraConfig = useVoiceStore((s) => s.cameraConfig);
  const micPermissionDenied = useVoiceStore((s) => s.micPermissionDenied);
  const echoCancellation = useVoiceStore((s) => s.echoCancellation);
  const noiseSuppression = useVoiceStore((s) => s.noiseSuppression);
  const autoGainControl = useVoiceStore((s) => s.autoGainControl);
  const rnnoiseEnabled = useVoiceStore((s) => s.rnnoiseEnabled);
  const voiceGateEnabled = useVoiceStore((s) => s.voiceGateEnabled);
  const voiceGateThresholdDb = useVoiceStore((s) => s.voiceGateThresholdDb);
  const pttActive = useVoiceStore((s) => s.pttActive);

  const lastMicGenRef = useRef(0);
  const audioSessionRef = useRef<(() => void) | null>(null);
  const releaseAudioSession = useCallback(() => {
    const release = audioSessionRef.current;
    audioSessionRef.current = null;
    release?.();
  }, []);

  // Voice gate configuration. Independent of the room: the gate sits in the
  // long-lived mic graph, and the settings meter reads it before a call too.
  useEffect(() => {
    AudioManager.getInstance().setVoiceGate(resolveVoiceGateConfig({
      enabled: voiceGateEnabled,
      thresholdDb: voiceGateThresholdDb,
      pushToTalk: pttActive,
    }));
  }, [voiceGateEnabled, voiceGateThresholdDb, pttActive]);

  const updateParticipants = useCallback(() => {
    const r = roomRef.current;
    if (!r) return;
    const republish = _republishTrackers.get(r);
    // The local share's lifecycle, owned by utils/screenShare: true from a
    // successful publish until the share stops, and so across a republish.
    const localShareLive = useVoiceStore.getState().isScreenSharing;

    // Carry-forward: snapshot previous participants for cachedUser preservation
    const prevParticipants = useVoiceStore.getState().participants;
    const prevCacheMap = new Map<string, User | null>();
    for (const prev of prevParticipants) {
      prevCacheMap.set(prev.identity, prev.cachedUser);
    }

    const allParticipants: ParticipantInfo[] = [];
    const processParticipant = (p: Participant, isLocal: boolean) => {
      if (!p.identity) return;
      const { username } = parseIdentity(p.identity);
      const userId = parseIdentity(p.identity).userId;

      const memberMatch = useSpaceStore.getState().members.find(m => m.userId === userId);
      let cachedUser: User | null;

      if (memberMatch) {
        // Fresh data available — use and update cache
        cachedUser = memberMatch.user as User;
      } else if (isLocal) {
        cachedUser = useAuthStore.getState().user;
      } else {
        // Space switched — carry forward from previous cycle
        const state = useSpaceStore.getState();
        cachedUser = state.dmChannels.find(dm => dm.id === useVoiceStore.getState().activeDmCall?.dmChannelId)?.members.find(member => member.id === userId)
          ?? prevCacheMap.get(p.identity) ?? null;
      }
      let audioTrack: MediaStreamTrack | null = null;
      let videoTrack: MediaStreamTrack | null = null;
      let screenTrack: MediaStreamTrack | null = null;
      let screenAudioTrack: MediaStreamTrack | null = null;
      let lkVideoTrack: Track | null = null;
      let lkScreenTrack: Track | null = null;
      let hasScreenSharePublication = false;
      let hasCameraPublication = false;
      p.trackPublications.forEach((pub) => {
        // Detect screen share publication even if unsubscribed
        if (pub.source === Track.Source.ScreenShare) hasScreenSharePublication = true;
        // Detect camera publication even if unsubscribed (for unwatched cameras)
        if (pub.source === Track.Source.Camera) hasCameraPublication = true;

        const track = pub.track;
        if (!track) return;
        // Strict check: Track must be subscribed AND not muted to be considered "active"
        if (pub.isMuted) return;
        if (!isLocal && !pub.isSubscribed) return;

        const mt = track.mediaStreamTrack;
        if (!mt || mt.readyState !== 'live') return;

        if (pub.source === Track.Source.Microphone) audioTrack = mt;
        else if (pub.source === Track.Source.Camera && p.isCameraEnabled) { videoTrack = mt; lkVideoTrack = track; }
        else if (pub.source === Track.Source.ScreenShare) { screenTrack = mt; lkScreenTrack = track; }
        else if (pub.source === Track.Source.ScreenShareAudio) screenAudioTrack = mt;
      });

      const userState = useVoiceStore.getState().voiceUserStates.get(userId);
      let isPartDeafened = false;
      let isPartMuted = !p.isMicrophoneEnabled;

      if (isLocal) {
        // Compute effective state: user intent || server enforcement
        const vs = useVoiceStore.getState();
        const cvId = vs.currentVoiceChannelId;
        const localMyId = useAuthStore.getState().user?.id;
        const localSpaceId = cvId ? useSpaceStore.getState().channelToSpaceMap.get(cvId) : null;
        const localKey = (localSpaceId && localMyId) ? `${localSpaceId}:${localMyId}` : '';
        isPartMuted = vs.isMuted || vs.spaceMutedUserIds.has(localKey) || vs.permissionMutedUserIds.has(localKey)
          || vs.micPermissionDenied || isAfkVoiceChannel(useSpaceStore.getState().spaces, cvId);
        isPartDeafened = vs.isDeafened || vs.spaceDeafenedUserIds.has(localKey);
      } else {
        isPartDeafened = userState?.isDeafened ?? useVoiceStore.getState().deafenedUserIds.has(userId);
        const voice = useVoiceStore.getState();
        const channelId = voice.currentVoiceChannelId;
        const spaces = useSpaceStore.getState();
        const spaceId = channelId ? spaces.channelToSpaceMap.get(channelId) : null;
        isPartMuted = isPartMuted
          || isVoiceFlagIn(voice.spaceMutedUserIds, spaceId, userId, channelId)
          || isVoiceFlagIn(voice.permissionMutedUserIds, spaceId, userId, channelId)
          || isAfkVoiceChannel(spaces.spaces, channelId);
      }

      allParticipants.push({
        identity: p.identity,
        userId,
        username,
        cachedUser,
        isMuted: isPartMuted,
        isDeafened: isPartDeafened,
        isCameraOn: hasCameraPublication && p.isCameraEnabled, // True even when unsubscribed
        // The share, not its current publication: a republish's gap between
        // two publications is not a share ending and starting again (no tile
        // loss, no stream_ended/started cue, no watcher reset). A remote share
        // is live while published (even unsubscribed) or bridged by its
        // sharer's announcement; our own is the lifecycle screenShare keeps.
        isScreenSharing: isLocal
          ? localShareLive
          : hasScreenSharePublication || (republish?.isBridging(p.identity) ?? false),
        isLocal,
        audioTrack,
        videoTrack,
        screenTrack,
        screenAudioTrack,
        lkVideoTrack,
        lkScreenTrack,
      });
    };
    processParticipant(r.localParticipant, true);
    r.remoteParticipants.forEach((p) => processParticipant(p, false));
    useVoiceStore.getState().setParticipants(allParticipants);
    SpeakingDetector.getInstance().syncTracks(allParticipants);
  }, []);

  const handleDataReceived = useCallback((
    room: Room,
    payload: Uint8Array,
    participant: RemoteParticipant | undefined,
    republish: StreamRepublishTracker,
    resume: StreamResumeMemory,
  ) => {
    // Try the stream_watch protocol first (typed parser; returns null on non-matches).
    if (participant) {
      const sw = parseStreamWatch(payload);
      if (sw) {
        // Both sides of the watcher set are LiveKit identities: the sharer's
        // (the one string every client in the room shares, where its user id
        // is per instance) and the viewer's, so ParticipantDisconnected can
        // evict cleanly. An older viewer's ping is placed through the
        // participant it names by user id, or dropped when none matches.
        const sharerIdentity = streamWatchKey(sw, useVoiceStore.getState().participants);
        if (sharerIdentity) {
          useVoiceStore.getState().recordStreamWatch(sharerIdentity, participant.identity, sw.watching);
        }
        return;
      }
      const signal = parseShareSignal(payload);
      if (signal === 'stream_republish') {
        // The sender's next screen-share unpublish is a codec swap, not the end.
        republish.announce(participant.identity);
        return;
      }
      if (signal === 'stream_resume') {
        // The sender's full reconnect brought its share back.
        if (resume.resumeAnnounced(participant.identity)) resumeIfPublished(room, resume, participant.identity);
        return;
      }
      if (signal === 'stream_stop') {
        resume.stopAnnounced(participant.identity);
        return;
      }
    }
    try {
      const text = new TextDecoder().decode(payload);
      const msg = JSON.parse(text);
      if (msg.type === 'deafen' && participant) {
        const { userId } = parseIdentity(participant.identity);
        useVoiceStore.getState().setUserDeafened(userId, msg.deafened === true);
        updateParticipants();
      }
    } catch (err) {
      if (_reportedInvalidData.has(room)) return;
      _reportedInvalidData.add(room);
      recordVoiceFailure('voice-data-invalid', err, 'warning');
    }
  }, [updateParticipants]);

  // Handle Input Device & Mute Logic via AudioManager
  // Mute uses setMicrophoneEnabled(false) to keep the track published (silence frames)
  // instead of unpublishTrack() which tears down the WebRTC transport.
  // This preserves the Web Audio pipeline for future AudioWorklet nodes (e.g. RNNoise).
  useEffect(() => {
    const r = roomRef.current;
    if (!r) return;

    let cancelled = false;
    const isCurrentRoom = () => !cancelled && roomRef.current === r;

    // Compute effective mute/deafen: user intent || server enforcement
    const vs = useVoiceStore.getState();
    const cvId = vs.currentVoiceChannelId;
    const effMyId = useAuthStore.getState().user?.id;
    const effSpaceId = cvId ? useSpaceStore.getState().channelToSpaceMap.get(cvId) : null;
    const effKey = (effSpaceId && effMyId) ? `${effSpaceId}:${effMyId}` : '';
    const effectiveMuted = afk || isMuted || spaceMutedUserIds.has(effKey) || permissionMutedUserIds.has(effKey);
    const effectiveDeafened = isDeafened || spaceDeafenedUserIds.has(effKey);

    // A mute cannot wait for the reconnect: the old transport may still carry
    // audio. Everything else does, through the run that follows it.
    if (!isConnected) {
      if (effectiveMuted || effectiveDeafened) {
        void silenceWhileReconnecting(r).catch((err: unknown) => console.error('[LiveKit] Failed to mute while reconnecting:', err));
      }
      return;
    }

    const syncMic = async () => {
      let failure: VoiceFailure = 'voice-device-failed';
      try {
        if (!isCurrentRoom()) return;
        const audioManager = AudioManager.getInstance();

        // Sync voice processing settings to AudioManager
        audioManager.setVoiceProcessing({ echoCancellation, noiseSuppression, autoGainControl });
        const micPub = r.localParticipant.getTrackPublications()
          .find(p => p.source === Track.Source.Microphone);

        // Mic permission denied — user joined as a listener. Tear down any
        // stale publication (defensive: should not exist on first join, but
        // covers the edge where permission was revoked mid-call) and skip
        // the publish branch entirely. Re-attempt is gated behind the
        // `requestMicPermission` user-gesture path which clears the flag
        // and triggers this effect to re-run via its dep.
        if (micPermissionDenied) {
          if (micPub?.track) {
            await r.localParticipant.unpublishTrack(micPub.track as LocalAudioTrack).catch(() => {});
          }
          return;
        }

        // If effectively muted or deafened, mute the track in-place (keep it published)
        if (effectiveMuted || effectiveDeafened) {
          if (micPub?.track && !micPub.isMuted) {
            await r.localParticipant.setMicrophoneEnabled(false);
          }
          return;
        }
        await audioManager.setRnnoiseEnabled(rnnoiseEnabled);
        if (!isCurrentRoom()) return;

        // Not muted — ensure the AudioManager pipeline is on the right device
        // and at the right volume, then republish if the published track is
        // stale or missing.
        try {
          await audioManager.setInputDevice(inputDeviceId);
        } catch (err) {
          if (!isCurrentRoom()) return;
          // Late denial (e.g. iOS standalone PWA where the pre-arm in
          // `joinVoiceChannel` ran inside the gesture but the prompt is
          // delivered out-of-band; the user denies after `room.connect()`
          // has already succeeded). Promote to the listener-mode flag so
          // we don't loop forever trying to re-acquire.
          if (mediaErrorName(err) === 'NotAllowedError') {
            useVoiceStore.getState().setMicPermissionDenied(true);
            useUIStore.getState().addToast(
              i18n.t('voice:feedback.micDeniedListener'),
              'warning',
            );
            return;
          }
          // The chosen microphone is gone: use the default one, through the
          // run that the store change starts.
          if (isMissingDeviceError(err) && inputDeviceId !== 'default') {
            recordVoiceFailure('voice-device-failed', err, 'warning');
            useVoiceStore.getState().setInputDevice('default');
            useUIStore.getState().addToast(i18n.t('voice:feedback.micDisconnectedDefault'), 'warning');
            return;
          }
          throw err;
        }
        if (!isCurrentRoom()) return;
        audioManager.setInputVolume(inputVolume);
        failure = 'voice-track-failed';
        await republishMicrophone(r, lastMicGenRef, () => roomRef.current === r);
      } catch (err) {
        console.error('[LiveKit] Failed to sync mic state:', err);
        if (isCurrentRoom()) recordVoiceFailure(failure, err);
      }
    };

    let syncing = false;
    let syncAgain = false;
    const requestSync = () => {
      if (syncing) {
        syncAgain = true;
        return;
      }
      syncing = true;
      void syncMic().finally(() => {
        syncing = false;
        if (syncAgain && isCurrentRoom()) {
          syncAgain = false;
          requestSync();
        }
      });
    };
    const onPermissionsChanged = (_previous: unknown, participant: Participant) => {
      if (participant === r.localParticipant) requestSync();
    };
    requestSync();
    const unsubscribeResume = AudioManager.getInstance().onResumed(requestSync);
    r.on(RoomEvent.ParticipantPermissionsChanged, onPermissionsChanged);

    return () => {
      cancelled = true;
      unsubscribeResume();
      r.off(RoomEvent.ParticipantPermissionsChanged, onPermissionsChanged);
    };
  }, [afk, isMuted, isDeafened, spaceMutedUserIds, spaceDeafenedUserIds, permissionMutedUserIds, inputDeviceId, inputVolume, isConnected, echoCancellation, noiseSuppression, autoGainControl, rnnoiseEnabled, micPermissionDenied]);

  // Subscribe to upstream-input-track-end events from AudioManager whenever a
  // room is connected. The published mic track is a clone of a WebAudio
  // destination node and never ends on hardware loss; only the upstream
  // getUserMedia track does. AudioManager owns that signal — we react to it.
  useEffect(() => {
    if (!isConnected) return;
    const am = AudioManager.getInstance();
    const subscriberRoom = roomRef.current;

    const unsubscribe = am.onInputTrackEnded(async () => {
      // Room was replaced or torn down between event emission and handler run.
      if (roomRef.current !== subscriberRoom || !subscriberRoom) return;

      const deviceId = useVoiceStore.getState().inputDeviceId;
      let copy: 'micRestoreFailed' | 'micPermissionRevoked' | 'micDisconnectedDefault' | 'micDisconnected' = 'micRestoreFailed';

      try {
        // Probe is intentionally constraint-free — we want to know whether the
        // device is reachable, not whether full voice constraints succeed. Adding
        // constraints here would create probe-vs-acquire skew (probe might fail
        // for a constraint that AudioManager would have negotiated around).
        const probe = await navigator.mediaDevices.getUserMedia({
          audio: deviceId === 'default' ? true : { deviceId: { exact: deviceId } },
        });
        probe.getTracks().forEach(t => t.stop());

        // Probe succeeded — device is back. Re-acquire and force a republish.
        if (roomRef.current !== subscriberRoom) return;
        try {
          await am.setInputDevice(deviceId);
          if (roomRef.current !== subscriberRoom) return;
          await republishMicrophone(subscriberRoom, lastMicGenRef, () => roomRef.current === subscriberRoom);
          return;
        } catch (err) {
          // copy already holds 'Microphone could not be restored'
          recordVoiceFailure('voice-device-failed', err);
        }
      } catch (err) {
        recordVoiceFailure('voice-device-failed', err, 'warning');
        if (mediaErrorName(err) === 'NotAllowedError') {
          copy = 'micPermissionRevoked';
        } else if (isMissingDeviceError(err)) {
          if (deviceId !== 'default') {
            // The configured device disappeared. Fall back to default — the
            // store update triggers syncMic via its dep array, which calls
            // republishMicrophone with the freshly acquired default stream.
            useVoiceStore.getState().setInputDevice('default');
            copy = 'micDisconnectedDefault';
          } else {
            copy = 'micDisconnected';
          }
        } else {
          copy = 'micRestoreFailed';
        }
      }

      if (roomRef.current !== subscriberRoom) return;
      // Closed feedback-key union above covers every microphone outcome.
      useUIStore.getState().addToast(i18n.t(`voice:feedback.${copy}`), 'warning');
    });

    return () => { unsubscribe(); };
  }, [isConnected]);

  // Hot-swap the camera source when cameraDeviceId changes mid-call.
  // Compares against the published track's actual deviceId (getSettings().deviceId)
  // rather than a memoised previous store value, so the null → explicit-same-device
  // transition is a correct no-op.
  useEffect(() => {
    const r = roomRef.current;
    // A phone goes by the side the camera is on (selectCameraFacing).
    if (!r || !isConnected || !isCameraOn || usesCameraFacing()) return;

    const camPub = r.localParticipant.getTrackPublications()
      .find(p => p.source === Track.Source.Camera);
    if (!camPub?.track) return;

    const currentDeviceId = camPub.track.mediaStreamTrack?.getSettings().deviceId;
    const target = cameraDeviceId;

    if (target === null) return;            // "Auto" never force-switches a live publication
    if (currentDeviceId === target) return; // already on target

    const myGen = ++switchCameraGenRef.current;

    // Race semantics: if the effect re-fires while this IIFE is in flight
    // (rapid dropdown changes), the newer firing will increment the gen.
    // This IIFE's catch then no-ops its store rollback — the newer attempt
    // owns the canonical store state.
    (async () => {
      const prev = currentDeviceId ?? null;
      try {
        try {
          await r.switchActiveDevice('videoinput', target);
        } catch (hotSwapErr) {
          // Android Camera2 HALs often reject opening a second lens while the
          // first camera session is still active. Release the current track
          // cleanly and re-open on the requested lens before treating it as a
          // failure.
          console.warn('[LiveKit] Camera hot-swap failed, retrying with track restart:', hotSwapErr);
          const options = buildCameraOptions();
          markIntentionalCameraOff();
          await r.localParticipant.setCameraEnabled(false);
          if (myGen !== switchCameraGenRef.current) return;
          await r.localParticipant.setCameraEnabled(
            true,
            {
              resolution: options.capture,
              frameRate: options.capture.frameRate,
              deviceId: target,
            },
            options.publish,
          );
        }
      } catch (err) {
        console.error('[LiveKit] Camera hot-swap failed:', err);
        recordVoiceFailure('voice-device-failed', err);
        // A newer device-switch attempt has superseded ours. Don't write stale
        // rollback state; let the newer attempt's outcome stand.
        if (myGen !== switchCameraGenRef.current) {
          useUIStore.getState().addToast(i18n.t('voice:feedback.cameraSwitchFailed'), 'warning');
          return;
        }
        const stillLive = camPub.track?.mediaStreamTrack?.readyState === 'live';
        if (stillLive && prev) {
          useVoiceStore.getState().setCameraDeviceId(prev);
        } else if (stillLive) {
          useVoiceStore.getState().setCameraDeviceId(null);
        } else {
          // Track is dead — disable the camera entirely. Mark the flag now to
          // suppress the already-queued `ended` event on the dead track.
          markIntentionalCameraOff();
          // Re-mark immediately before the disable: LiveKit may synthesize a
          // second `ended` event during teardown, and the flag is consumed once.
          // markIntentionalCameraOff is idempotent.
          markIntentionalCameraOff();
          await r.localParticipant.setCameraEnabled(false).catch(() => {});
          useVoiceStore.setState({ isCameraOn: false });
          broadcastVoiceStatus();
        }
        useUIStore.getState().addToast(i18n.t('voice:feedback.cameraSwitchFailed'), 'warning');
      }
    })();
  }, [cameraDeviceId, isCameraOn, isConnected]);

  // An admin changing the channel's voice quality reaches people already in
  // the call; the join path below covers everyone arriving afterwards.
  useEffect(() => {
    const r = roomRef.current;
    if (!r || !isConnected) return;
    void applyMicBitrate(r, channelVoiceBitrateKbps);
  }, [channelVoiceBitrateKbps, isConnected]);

  // A quality change (own choice or the instance's camera policy) reaches a
  // live camera without republishing it.
  useEffect(() => {
    const r = roomRef.current;
    if (!r || !isConnected || !isCameraOn) return;
    void requestCameraQuality(r);
  }, [cameraConfig, isConnected, isCameraOn]);

  const connect = useCallback(async (channelId: string, isDm?: boolean, options?: VoiceConnectOptions) => {
    if (!options?.auto) cancelVoiceAutoRejoin();
    const storedId = isDm ? `dm-${channelId}` : channelId;
    if (connectedChannelRef.current === storedId && roomRef.current?.state === ConnectionState.Connected) return;

    // Entering a DM call: drop any space voice channel we're still "in" on the
    // client. Done synchronously (before any await) so the sidebar updates
    // immediately. See clearSpaceVoiceForDmCall for why currentVoiceChannelId
    // must be cleared here — otherwise the DM call's participants render against
    // the old space channel and we appear to still be sitting in it.
    if (isDm) clearSpaceVoiceForDmCall();

    // Register voice state with the WS server after LiveKit connects (not for DM calls)
    const registerWithServer = () => {
      if (isDm) return;
      wsSend({ type: 'voice_join', channelId });
      broadcastVoiceStatus();
    };
    const gen = ++_connectGeneration;
    const manager = AudioManager.getInstance();
    const previousAudio = audioSessionRef.current;
    const currentAudio = manager.acquireAudioSession();
    audioSessionRef.current = currentAudio;
    previousAudio?.();

    // Leaving the previous room discards its watches: `watchingStreams` is
    // viewer-scoped (keyed by user id), so without this a watch set in room
    // A would auto-subscribe a same-user share met in room B. Runs
    // synchronously (before any await) so a sidebar Assistir that joins and
    // then sets its watch keeps only the new room's intent.
    useVoiceStore.setState({ watchingStreams: new Set() });

    // Quarantine the previous room synchronously (before any await): its
    // handlers guard on `roomRef.current === <its room>`, and its republish /
    // resume memories could otherwise re-add watches (e.g. a `stream_resume`
    // arriving mid-switch) that the new room would then auto-subscribe.
    // The async SDK teardown still happens below; only the destroy is
    // awaited there, never a second state clear that could wipe the new
    // room's intent. (AppLayout remounts can lose roomRef while _activeRoom
    // survives, hence the OR.)
    const roomToDisconnect = roomRef.current || _activeRoom;
    roomRef.current = null;
    _activeRoom = null;
    if (roomToDisconnect) clearRoomStreamState(roomToDisconnect);
    // Start tearing the old room down immediately (before any await): if
    // this attempt is superseded or unmounted while `resumeContext()` is
    // still pending, nobody else holds a reference to destroy it. Every path
    // below awaits this same promise; awaiting it never clears watch intent.
    const oldRoomTeardown = (async () => {
      if (!roomToDisconnect) return;
      try {
        console.log('[LiveKit] Destroying previous room:', roomToDisconnect.name);
        await destroyRoom(roomToDisconnect);
      } catch (err) {
        console.warn('Error disconnecting from previous room:', err);
      }
    })();

    // Ensure AudioContext is created and resumed before tracks arrive
    try {
      await manager.resumeContext();
    } catch (error) {
      if (audioSessionRef.current === currentAudio) releaseAudioSession();
      throw error;
    }
    if (gen !== _connectGeneration) {
      await oldRoomTeardown;
      return;
    }

    // 1. Reset state immediately to reflect "Loading/Switching" in UI
    SpeakingDetector.getInstance().clear();
    setRoom(null);
    useVoiceStore.getState().setParticipants([]);
    useVoiceStore.getState().setSpeakingParticipants(new Set());
    // Camera and screen share belong to the room being left: nothing of either
    // is published in the next one until the user starts it there.
    useVoiceStore.setState({ isCameraOn: false, isScreenSharing: false, screenShareSdr: false });
    setIsConnected(false);
    setIsConnecting(true);
    setConnectionState(ConnectionState.Connecting);
    useVoiceStore.getState().setVoiceConnectionStatus('connecting');
    setConnectionError(null);
    setConnectedChannelId(null); // Clear this so AppLayout knows we are transitioning

    useVoiceStore.getState().setConnectionError(null);
    useVoiceStore.getState().setIsLiveKitConnected(false);
    useVoiceStore.getState().setConnectionQuality('unknown');

    // 2. Join the teardown started above (refs already nulled so the old
    // room's terminal events stay inert while tearing down).
    // This handles cases where AppLayout might have remounted, losing roomRef but leaving _activeRoom alive.
    // A channel switch retains pre-armed capture.
    try {
      // Media endpoint may be independently hosted; its private credentials
      // are issued only by the authenticated current-server API.
      const [{ token, url }] = await Promise.all([
        isDm ? api.livekit.dmToken(channelId) : api.livekit.token(channelId),
        oldRoomTeardown,
      ]);
      if (gen !== _connectGeneration) return;
      // A space voice channel carries the admin's chosen microphone quality;
      // a DM call has none, and LiveKit's default stays.
      const channelBitrateKbps = isDm
        ? null
        : useSpaceStore.getState().channels?.find((c) => c.id === channelId)?.voiceBitrateKbps ?? null;
      useVoiceStore.setState({ channelVoiceBitrateKbps: channelBitrateKbps });
      const audioPreset = audioPresetForKbps(channelBitrateKbps);
      const newRoom = new Room({
        adaptiveStream: true, dynacast: true,
        // Room merges these over its own defaults, so an `audioPreset` key
        // holding undefined would erase the default instead of keeping it.
        publishDefaults: { videoCodec: 'h264', simulcast: true, ...(audioPreset && { audioPreset }) },
      });
      roomRef.current = newRoom;
      // This room's own tracker. Its handlers use it directly, and act only
      // while the room is current: a replaced room's late events belong to
      // nothing the user still sees.
      const republish = new StreamRepublishTracker((identity) => {
        // The announced republish never produced a new track: the share ended.
        if (roomRef.current !== newRoom) return;
        endRemoteStream(identity);
        updateParticipants();
      });
      _republishTrackers.set(newRoom, republish);
      const resume = new StreamResumeMemory();
      _resumeMemories.set(newRoom, resume);
      // Set when the room goes Reconnecting, which is a full reconnect: a
      // signal resume only goes SignalReconnecting.
      let fullReconnect = false;
      let initialConnectPending = true;

      const isCurrent = () => roomRef.current === newRoom;
      const guardedUpdate = () => { if (isCurrent()) updateParticipants(); };
      newRoom.on(RoomEvent.ParticipantConnected, (participant) => {
        guardedUpdate();
        // Notify new participant of our effective deafen state
        const vsConn = useVoiceStore.getState();
        const cvIdConn = vsConn.currentVoiceChannelId;
        const connMyId = useAuthStore.getState().user?.id;
        const connSpaceId = cvIdConn ? useSpaceStore.getState().channelToSpaceMap.get(cvIdConn) : null;
        const connKey = (connSpaceId && connMyId) ? `${connSpaceId}:${connMyId}` : '';
        const effDeaf = vsConn.isDeafened || vsConn.spaceDeafenedUserIds.has(connKey);
        if (effDeaf) {
          const encoder = new TextEncoder();
          newRoom.localParticipant.publishData(
            encoder.encode(JSON.stringify({ type: 'deafen', deafened: true })),
            { reliable: true }
          ).catch(() => { });
        }
      });
      newRoom.on(RoomEvent.ParticipantDisconnected, (participant: RemoteParticipant) => {
        // Left between a republish's two publications: its share ends with it.
        const bridgedShareEnded = republish.cancel(participant.identity);
        if (!isCurrent()) return;
        // While the room is not Connected the leave may be this room's own
        // full reconnect dropping every participant (Room.handleRestarting),
        // so a viewer stays in the watcher set. Every return to Connected
        // keeps only the viewers present then (`retainWatchers` below), which
        // also catches a viewer that really left in that window.
        if (newRoom.state === ConnectionState.Connected) {
          useVoiceStore.getState().evictWatcher(participant.identity);
        }
        if (bridgedShareEnded) {
          rememberWatchedShare(resume, participant.identity);
          endRemoteStream(participant.identity);
        }
        updateParticipants();
        // Clean up stale WS-based voice status for the departed participant.
        // Not in our own full reconnect: they did not leave, so the server has
        // no reason to send their status again.
        if (newRoom.state === ConnectionState.Connected) {
          const { userId } = parseIdentity(participant.identity);
          useVoiceStore.getState().clearVoiceUserStatus(userId);
        }
      });
      newRoom.on(RoomEvent.TrackSubscribed, (track, publication, participant) => {
        // LiveKit auto-attaches a hidden <audio> element for subscribed audio tracks.
        // GlobalAudioRenderer is the sole audio playback path with volume/attenuation/boost.
        // Detach LiveKit's internal element to prevent double-playback.
        if (track.kind === Track.Kind.Audio) {
          (track as RemoteAudioTrack).detach();
        } else if (publication.source === Track.Source.ScreenShare) {
          preferFullScreenShareLayer(track);
        }
        guardedUpdate();
      });
      newRoom.on(RoomEvent.TrackUnsubscribed, (track) => {
        if (track.kind === Track.Kind.Audio) {
          (track as RemoteAudioTrack).detach();
        }
        guardedUpdate();
      });
      newRoom.on(RoomEvent.LocalTrackPublished, (publication: LocalTrackPublication) => {
        if (publication.source === Track.Source.ScreenShare) {
          const { userId } = parseIdentity(newRoom.localParticipant.identity);
          useVoiceStore.getState().watchStream(userId);
          publication.track?.on(TrackEvent.Restarted, () => {
            scheduleScreenShareOverdrive(newRoom);
          });
        }
        if (publication.source === Track.Source.Camera) {
          const watchCapture = () => {
            const mst = publication.track?.mediaStreamTrack;
            if (!mst) return;
            // Replace any prior listener — on a re-publish the underlying track is new.
            mst.onended = async () => {
              // User-initiated camera-off → skip the probe + toast entirely.
              if (consumeIntentionalCameraOff()) return;
              // Room is tearing down or has been replaced → skip.
              if (roomRef.current !== newRoom) return;

              // Re-probe getUserMedia to distinguish hardware unplug from
              // OS-level permission revoke. Keep the probe short and tolerant.
              let copy: 'cameraUnavailable' | 'cameraPermissionRevoked' | 'cameraDisconnected' = 'cameraUnavailable';
              try {
                const probe = await openCameraPreview();
                probe.getTracks().forEach(t => t.stop());
                // Probe succeeded — reason is unknown; keep generic copy.
              } catch (err) {
                if (mediaErrorName(err) === 'NotAllowedError') copy = 'cameraPermissionRevoked';
                else if (isMissingDeviceError(err)) copy = 'cameraDisconnected';
                // Any other error → keep generic copy.
              }

              // The probe is async and may have taken time (especially if the
              // browser surfaced a permission prompt). If the user disconnected
              // while the probe was in flight, `roomRef.current` is no longer
              // `newRoom` — silently no-op so we don't mutate state or surface
              // a toast for a session the user has already left.
              if (roomRef.current !== newRoom) return;

              // Tear down camera state via the unified path. Mark intentional so
              // the disable's own track-end doesn't recurse into this handler.
              markIntentionalCameraOff();
              await roomRef.current.localParticipant.setCameraEnabled(false).catch(() => {});
              useVoiceStore.setState({ isCameraOn: false });
              broadcastVoiceStatus();
              // Closed feedback-key union above covers every camera outcome.
              useUIStore.getState().addToast(i18n.t(`voice:feedback.${copy}`), 'warning');
            };
          };
          watchCapture();
          // Another lens or another device is another capture on the same track.
          publication.track?.on(TrackEvent.Restarted, watchCapture);
        }
        // NOTE: Microphone track-loss is handled at the AudioManager layer via
        // `onInputTrackEnded`, NOT here. The published mic track is a clone of
        // a WebAudio destination node and does not end on hardware loss — only
        // the upstream getUserMedia track does. See the `useEffect` that
        // subscribes to `AudioManager.onInputTrackEnded` above.
        guardedUpdate();
      });
      newRoom.on(RoomEvent.LocalTrackUnpublished, (publication: LocalTrackPublication) => {
        if (publication.source === Track.Source.ScreenShare) {
          // screenShare decides whether the share is over: a stop (ours, the
          // OS stop bar, the source ending) or a republish of the same share
          // (a codec change, a full reconnect). Only an end drops our own
          // stream from the watched set; a republish keeps it, or the local
          // tile would flicker until LocalTrackPublished puts it back.
          if (handleScreenShareUnpublished(newRoom)) {
            const { userId } = parseIdentity(newRoom.localParticipant.identity);
            useVoiceStore.getState().unwatchStream(userId);
          }
        }
        if (publication.source === Track.Source.ScreenShareAudio) {
          handleScreenShareAudioUnpublished(newRoom);
        }
        guardedUpdate();
      });
      newRoom.on(RoomEvent.TrackMuted, guardedUpdate);
      newRoom.on(RoomEvent.TrackUnmuted, guardedUpdate);
      newRoom.on(RoomEvent.ParticipantMetadataChanged, guardedUpdate);
      newRoom.on(RoomEvent.TrackPublished, (publication: RemoteTrackPublication, participant: RemoteParticipant) => {
        if (!isCurrent()) return;
        if (
          publication.source !== Track.Source.ScreenShare &&
          publication.source !== Track.Source.ScreenShareAudio
        ) {
          // A camera turned off and on again is a new publication: one the
          // user stopped watching stays off.
          subscribeIfWanted(publication, participant.identity);
        } else if (publication.source === Track.Source.ScreenShareAudio) {
          // Stream tracks follow the watch state, and the watch click only
          // subscribed what was published then. System Audio can be turned on
          // mid-stream, so audio arriving for a stream being watched joins it.
          subscribeIfWanted(publication, participant.identity);
        } else if (republish.completeWithPublication(participant.identity)) {
          // The new track of an announced republish: a viewer who was watching
          // keeps watching without clicking Watch again. Its audio, published
          // after the video, is picked up by the branch above.
          subscribeIfWanted(publication, participant.identity);
        } else {
          // A share this viewer watched before a full reconnect, back.
          const stream = resume.takeOnPublication(participant.identity);
          if (stream) {
            resumeRemoteStream(newRoom, participant.identity, stream);
          } else {
            // A sidebar Assistir that set `watchingStreams` before the share
            // was published (join in flight): subscribe + ping now so one
            // click is enough. No cue here; it played at the click.
            const watcherUserId = parseIdentity(participant.identity).userId;
            if (useVoiceStore.getState().watchingStreams.has(watcherUserId)) {
              subscribeIfWanted(publication, participant.identity);
              newRoom.localParticipant
                .publishData(encodeStreamWatch(streamWatchFor({ userId: watcherUserId, identity: participant.identity }, true)), { reliable: true })
                .catch(() => {});
            }
          }
        }
        updateParticipants();
      });
      newRoom.on(RoomEvent.TrackUnpublished, (publication: RemoteTrackPublication, participant: RemoteParticipant) => {
        if (!isCurrent()) return;
        // An announced republish keeps the watch and the stream's audio
        // settings for the next publication; anything else ends the share.
        if (
          publication.source === Track.Source.ScreenShare
          && !republish.bridgeRemoval(participant.identity)
        ) {
          rememberWatchedShare(resume, participant.identity);
          endRemoteStream(participant.identity);
        }
        updateParticipants();
      });
      newRoom.on(RoomEvent.DataReceived, (payload: Uint8Array, participant?: RemoteParticipant, kind?: DataPacket_Kind, topic?: string) => {
        if (!isCurrent()) return;
        if (isGameTopic(topic)) {
          // A game's bytes are never read as a voice signal, with or without a game open.
          if (participant) {
            dispatchGameData({
              topic, payload, identity: participant.identity, reliable: kind === DataPacket_Kind.RELIABLE,
              ...(gamePerfEnabled && { receivedAt: sharedNow() }),
            });
          }
          return;
        }
        handleDataReceived(newRoom, payload, participant, republish, resume);
      });
      newRoom.on(RoomEvent.ConnectionQualityChanged, (quality: ConnectionQuality, participant: Participant) => {
        const normalizedQuality = toVoiceConnectionQuality(quality);
        useVoiceStore.getState().setConnectionQuality(normalizedQuality, participant.identity);
        if (participant.identity === newRoom.localParticipant.identity) {
          useVoiceStore.getState().setConnectionQuality(normalizedQuality);
        }
      });
      newRoom.on(RoomEvent.SignalReconnecting, () => {
        if (roomRef.current === newRoom) {
          useVoiceStore.getState().setVoiceConnectionStatus('reconnecting');
        }
      });
      newRoom.on(RoomEvent.ConnectionStateChanged, (state) => {
        if (roomRef.current === newRoom) {
          const reconnecting = state === ConnectionState.Reconnecting || state === ConnectionState.SignalReconnecting;
          recordDiagnostic({ event: 'voice-state', subsystem: 'voice', level: reconnecting ? 'warning' : 'info', state });
          setConnectionState(state);
          const connected = state === ConnectionState.Connected;
          const connecting = state === ConnectionState.Connecting || reconnecting;

          setIsConnected(connected);
          setIsConnecting(connecting);

          // One update, so no subscriber sees the room disconnected but not
          // yet reconnecting (SoundController would play a leave). Both kinds
          // of reconnect count: a signal resume and a full reconnect.
          useVoiceStore.setState({
            isLiveKitConnected: connected,
            voiceConnectionStatus: connected ? 'connected' : reconnecting ? 'reconnecting'
              : state === ConnectionState.Connecting ? 'connecting' : 'disconnected',
          });

          if (state === ConnectionState.Reconnecting) {
            fullReconnect = true;
            resume.hold();
          }

          if (connected) {
            // A full reconnect republished every local track: the share goes
            // on if its publication came back, and ends here if not.
            settleScreenShareAfterReconnect(newRoom);
            // Viewers kept while the room was not Connected stay only if they
            // are here. A signal resume counts too: its signal is live again
            // (SignalResumed) before the room is Connected (Resumed, after the
            // ICE restart), so a viewer can really leave in between.
            useVoiceStore.getState().retainWatchers(new Set(newRoom.remoteParticipants.keys()));
            if (fullReconnect) {
              fullReconnect = false;
              // The shares this viewer was watching come back as they are
              // published again (the rest through TrackPublished).
              for (const identity of resume.selfReconnected()) resumeIfPublished(newRoom, resume, identity);
            }
            // On LiveKit reconnect, re-register with WS server (server may have restarted)
            if (connectedChannelRef.current) {
              registerWithServer();
            }
            updateParticipants();
            if (useVoiceStore.getState().isScreenSharing) {
              scheduleScreenShareOverdrive(newRoom);
            }
          }
        }
      });
      newRoom.on(RoomEvent.Disconnected, (reason?: DisconnectReason) => {
        // A full reconnect that gave up: a share it had withdrawn ends here.
        settleScreenShareAfterReconnect(newRoom);
        if (roomRef.current !== newRoom) return;
        republish.clear();
        recordDiagnostic({ event: 'voice-state', subsystem: 'voice', level: reason === DisconnectReason.CLIENT_INITIATED ? 'info' : 'warning', state: 'disconnected', reason });
        resume.clear();
        // The SDK emits Disconnected before rejecting an initial connect.
        // Keep that attempt current so its catch can report the failure.
        if (!initialConnectPending) _connectGeneration++;
        AudioManager.getInstance().releaseInputStream();
        releaseAudioSession();
        SpeakingDetector.getInstance().clear();
        setConnectionState(ConnectionState.Disconnected);
        setIsConnecting(false);
        setConnectedChannelId(null);
        roomRef.current = null; _activeRoom = null; setIsConnected(false); setRoom(null);
        // Batch participants + connected into one setState to prevent SoundController
        // from seeing intermediate states (e.g., participants empty but still "connected"
        // → triggers user_leave sound before the disconnect sound).
        useVoiceStore.getState().setSpeakingParticipants(new Set());
        useVoiceStore.setState({ participants: [], isLiveKitConnected: false });
        useVoiceStore.getState().setVoiceConnectionStatus('disconnected');

        // Semantic terminal reasons must never auto-retry. An exhausted network
        // reconnect keeps voice intent so VoiceControls can offer a user retry.
        const terminal = reason === DisconnectReason.DUPLICATE_IDENTITY
          || reason === DisconnectReason.PARTICIPANT_REMOVED
          || reason === DisconnectReason.ROOM_DELETED;
        if (terminal) {
          useVoiceStore.getState().handleForceDisconnect();
        } else if (reason !== DisconnectReason.CLIENT_INITIATED) {
          setConnectionError('network_disconnect');
          useVoiceStore.getState().setConnectionError('network_disconnect');
          // An attempt that never connected is reported by its caller.
          if (!initialConnectPending) startVoiceAutoRejoin(channelId, isDm === true, connectRef.current);
        }
      });

      await newRoom.connect(url, token, { autoSubscribe: false });
      initialConnectPending = false;
      if (gen !== _connectGeneration) { destroyRoom(newRoom); return; }
      _activeRoom = newRoom;
      connectedChannelRef.current = storedId;
      setConnectedChannelId(storedId);
      setRoom(newRoom);
      setIsConnected(true);
      useVoiceStore.getState().setIsLiveKitConnected(true);
      useVoiceStore.getState().setVoiceConnectionStatus('connected');

      // Tell WS server we're in the voice channel now that LiveKit is connected
      registerWithServer();

      updateParticipants();

      // Subscribe to non-screen-share tracks from existing participants (safety net).
      // Screen shares follow the watch state: a sidebar Assistir that joined
      // with the share already published pre-set `watchingStreams`, so it
      // joins here instead of needing a second click in the grid.
      newRoom.remoteParticipants.forEach((rp) => {
        rp.trackPublications.forEach((pub) => {
          if (
            pub.source !== Track.Source.ScreenShare &&
            pub.source !== Track.Source.ScreenShareAudio
          ) {
            subscribeIfWanted(pub as RemoteTrackPublication, rp.identity);
            return;
          }
          const watcherUserId = parseIdentity(rp.identity).userId;
          if (useVoiceStore.getState().watchingStreams.has(watcherUserId)) {
            subscribeIfWanted(pub as RemoteTrackPublication, rp.identity);
            if (pub.source === Track.Source.ScreenShare) {
              newRoom.localParticipant
                .publishData(encodeStreamWatch(streamWatchFor({ userId: watcherUserId, identity: rp.identity }, true)), { reliable: true })
                .catch(() => {});
            }
          }
        });
      });

      // Initial mute state check
      const { isDeafened: wasDeafened } = useVoiceStore.getState();

      if (wasDeafened) {
        newRoom.remoteParticipants.forEach((p) => p.setVolume(0));
      }
      
      updateParticipants();
    } catch (err) {
      if (gen === _connectGeneration) {
        recordVoiceFailure('voice-connect-failed', err);
        // Usually gone already: the SDK reports Disconnected before it rejects.
        const failedRoom = roomRef.current;
        roomRef.current = null;
        if (failedRoom) {
          clearRoomStreamState(failedRoom);
          void Promise.resolve(destroyRoom(failedRoom)).catch((cause: unknown) => console.warn('Error disconnecting from failed room:', cause));
        }
        AudioManager.getInstance().releaseInputStream();
        releaseAudioSession();
        setConnectionState(ConnectionState.Disconnected);
        if (options?.keepIntent && !isCallRefused(err)) {
          setConnectionError('network_disconnect');
          useVoiceStore.setState({
            participants: [], isLiveKitConnected: false,
            voiceConnectionStatus: 'disconnected', connectionError: 'network_disconnect',
          });
        } else {
          setConnectionError('connect_failed');
          useVoiceStore.getState().leaveVoice();
          useVoiceStore.getState().setConnectionError('connect_failed');
        }
      }
    }
    finally { if (gen === _connectGeneration) setIsConnecting(false); }
  }, [updateParticipants, handleDataReceived, releaseAudioSession]);
  connectRef.current = connect;

  const disconnect = useCallback(async () => {
    cancelVoiceAutoRejoin();
    const gen = ++_connectGeneration;
    // Release before SDK teardown, even if token fetching has not made a Room
    // yet. A late teardown must never stop a subsequent call's fresh capture.
    AudioManager.getInstance().releaseInputStream();
    releaseAudioSession();
    SpeakingDetector.getInstance().clear();
    deactivateHwOverdrive();
    connectedChannelRef.current = null;
    setConnectedChannelId(null);
    if (roomRef.current) {
      // Null out roomRef BEFORE destroying so that guardedUpdate() skips
      // during teardown. Without this, ParticipantDisconnected events fire
      // before RoomEvent.Disconnected, calling updateParticipants while
      // isLiveKitConnected is still true — SoundController plays user_leave
      // for departing participants alongside the disconnect sound.
      const roomToDestroy = roomRef.current;
      roomRef.current = null;
      _activeRoom = null;
      clearRoomStreamState(roomToDestroy);
      await destroyRoom(roomToDestroy);
      if (gen !== _connectGeneration) return;
    }
    setRoom(null);
    setIsConnected(false);
    setIsConnecting(false);
    setConnectionState(ConnectionState.Disconnected);
    useVoiceStore.getState().setVoiceConnectionStatus('disconnected');
    useVoiceStore.getState().setSpeakingParticipants(new Set());
    useVoiceStore.setState({ participants: [], isLiveKitConnected: false });
  }, [releaseAudioSession]);

  // A changed "Video from others" setting applies to the call at once.
  useEffect(() => {
    if (!room) return;
    return useVoiceStore.subscribe((state, previous) => {
      if (state.receiveVideoMode !== previous.receiveVideoMode) applyReceivePolicy(room);
    });
  }, [room]);

  const toggleMic = useCallback(async () => { 
    await AudioManager.getInstance().resumeContext();
    useVoiceStore.getState().toggleMic();
  }, []);

  useEffect(() => {
    updateParticipants();
  }, [voiceUserStates, isMuted, isDeafened, isScreenSharing, spaceMutedUserIds, spaceDeafenedUserIds, permissionMutedUserIds, updateParticipants]);

  useEffect(() => {
    if (!room) return;
    // Superseded by a newer run (config changed again, or the room went away)
    // while this one was still queued behind an in-flight update.
    let superseded = false;
    const updateActiveTracks = async () => {
      if (superseded) return;
      if (isScreenSharing) {
        // System Audio first: a toggle change publishes or withdraws only the
        // audio track, never the video.
        await syncScreenShareAudio(room);
        const opts = buildScreenShareOptions(screenShareConfig, room);
        if (!opts.canPublish) return;
        // Primary/backup codecs and policy are negotiation-bound, even when
        // local HEVC fallback keeps the same effective H264 primary. Quality
        // changes alone update the senders without republishing the capture.
        if (needsScreenShareRepublish(opts.publish)) {
          await republishScreenShare(room);
          return;
        }

        const screenPub = room.localParticipant.getTrackPublications().find(p => p.source === Track.Source.ScreenShare);
        if (screenPub?.videoTrack) {
          const mediaTrack = getMediaStreamTrack(screenPub.videoTrack);
          if (mediaTrack) {
            // The phone captures at its own shape; constraints would crop it.
            if (isAndroidWebView() || await configureSdrScreenCapture(mediaTrack, opts.capture)) {
              mediaTrack.contentHint = opts.contentHint;
            } else if (opts.capture.width > 0 && opts.capture.height > 0) {
              // Standard mode: apply resolution + frameRate together
              await mediaTrack.applyConstraints({ width: { ideal: opts.capture.width }, height: { ideal: opts.capture.height }, frameRate: { ideal: opts.capture.frameRate, min: 15 } });
            } else {
              // Native mode: apply frameRate only — never pass 0 to width/height
              await mediaTrack.applyConstraints({ frameRate: { ideal: opts.capture.frameRate, min: 15 } });
            }
            mediaTrack.contentHint = opts.contentHint;
          }
          // For native mode, recompute overdrive bitrate from actual track dimensions
          resolveNativeOverdrive(mediaTrack ?? null, screenShareConfig, opts);
          await applyOverdrive(room, Track.Source.ScreenShare, opts.overdrive);
        }
      }
      if (isCameraOn) { await applyOverdrive(room, Track.Source.Camera, buildCameraOptions().overdrive); }
    };
    _activeTrackUpdate = _activeTrackUpdate.then(updateActiveTracks).catch((err: unknown) => {
      // A run replaced meanwhile fails because its share or room is gone.
      if (superseded) return;
      console.warn('[LiveKit] Could not apply the new quality to the live tracks:', err);
      recordVoiceFailure('voice-track-failed', err);
    });
    return () => { superseded = true; };
  }, [room, screenShareConfig, screenShareFpsCap, streamingLimits, cameraConfig, isScreenSharing, isCameraOn]);

  // The cap it sets re-runs the effect above, which applies it to the live share.
  useEffect(() => {
    if (!room || !isScreenSharing) return;
    return startScreenShareGovernor(
      room,
      () => effectiveScreenShareConfig(useVoiceStore.getState().screenShareConfig, getStreamingLimits()).fps,
      (cap) => useVoiceStore.setState({ screenShareFpsCap: cap }),
    );
  }, [room, isScreenSharing]);

  useEffect(() => {
    return () => {
      cancelVoiceAutoRejoin();
      _connectGeneration++;
      SpeakingDetector.getInstance().clear();
      deactivateHwOverdrive();
      AudioManager.getInstance().releaseInputStream();
      releaseAudioSession();
      const roomToDestroy = roomRef.current;
      roomRef.current = null;
      _activeRoom = null;
      if (roomToDestroy) {
        clearRoomStreamState(roomToDestroy);
        void destroyRoom(roomToDestroy);
      }
    };
  }, [releaseAudioSession]);


  return { room, isConnected, isConnecting, connectionState, connectedChannelId, connectionError, connect, disconnect, toggleMic };
}
