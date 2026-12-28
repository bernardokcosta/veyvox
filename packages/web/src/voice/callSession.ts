import { Device } from 'mediasoup-client';
import type { MediaEvent } from '@veyvox/shared/src/protocol';
import { api } from '../api/client';
import { AudioManager } from '../audio/AudioManager';
import { SpeakingDetector } from '../audio/SpeakingDetector';
import { getWsConnected, wsSend } from '../hooks/useWebSocket';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore, type VoiceConnectOptions } from '../stores/voiceStore';
import i18n from '../i18n';
import { createConnectionSampler } from '../utils/connectionSample';
import { recordDiagnostic } from '../utils/diagnostics';
import { endScreenShare, screenShareAudioEnded } from '../utils/screenShare';
import { broadcastVoiceStatus, clearSpaceVoiceForDmCall } from '../utils/voice';
import { recordVoiceFailure } from '../utils/voiceDiagnostics';
import { CallMedia, type CallMediaState } from './callMedia';
import { rateConnection } from './connectionQuality';
import { setCallMedia } from './currentCall';
import { buildParticipants, RemoteShares } from './participants';
import { prepareCalls } from './prepareCalls';
import { ShareWatchers } from './shareWatchers';
import { WatchList } from './watchList';

/**
 * The call this client is in: joining, leaving, and staying in it.
 *
 * Who is in a call is the server's to say, over the WebSocket. This module asks for a
 * seat, hands the media events to `CallMedia` and writes what comes out of it to the
 * stores. Media goes on while the socket is away, so a short cut of it changes nothing
 * here at all.
 */

/** The server would not give a seat. Trying again changes nothing. */
export class CallRefusedError extends Error {
  override name = 'CallRefusedError';
}

const CONNECT_TIMEOUT_MS = 15_000;
const JOIN_RETRY_MS = 250;
/** The server keeps a seat this long for a client that lost its socket. */
export const SEAT_KEPT_MS = 60_000;
/**
 * After this long away the microphone must not come back unasked: a laptop that slept
 * in a call is opened hours later. The call stays selected, with a way to go back in.
 */
export const RETURN_WINDOW_MS = 180_000;
const WATCH_MS = 5_000;

interface Call {
  roomId: string;
  isDm: boolean;
  media: CallMedia;
  shares: RemoteShares;
  watchList: WatchList;
  watchers: ShareWatchers;
  releaseAudio: () => void;
  /** When this client last had a socket. Wall clock, which goes on while a computer sleeps. */
  lastOnlineAt: number;
  /** The server gave a seat once. Until then losing it means that joining failed. */
  hasJoined: boolean;
  stops: (() => void)[];
  settle: { resolve: () => void; reject: (error: Error) => void };
  joined: Promise<void>;
}

let current: Call | null = null;
/** Media events of a call this client has not begun yet: an accepted DM call may start before its news arrives. */
let early: { roomId: string; events: MediaEvent[] } | null = null;
const EARLY_LIMIT = 200;

// --- What the server says ---

export function receiveMedia({ channelId, ...event }: { channelId: string } & MediaEvent): void {
  if (current?.roomId === channelId) {
    current.media.handle(event);
    return;
  }
  if (event.event === 'ready' || early?.roomId !== channelId) {
    early = { roomId: channelId, events: [] };
  }
  if (early.events.length < EARLY_LIMIT) {
    early.events.push(event);
  }
}

/** The server gave no seat, or took it away. */
export function seatLost(roomId: string, isDisplaced: boolean): void {
  const call = current;
  if (call?.roomId !== roomId) {
    // A channel kept for another try after its call broke off.
    if (useVoiceStore.getState().currentVoiceChannelId === roomId) {
      useVoiceStore.getState().handleForceDisconnect();
    }
    return;
  }
  if (!call.hasJoined && !isDisplaced) {
    call.settle.reject(new CallRefusedError('The server gave no seat'));
    return;
  }
  end(call);
  if (call.isDm) {
    useVoiceStore.getState().setActiveDmCall(null);
  }
  useVoiceStore.getState().handleForceDisconnect();
  if (isDisplaced) {
    useUIStore.getState().addToast(i18n.t('voice:feedback.joinedOtherSession'), 'info');
  }
}

/**
 * A new session on the socket: the server knows nothing of what the old one did. Where
 * the socket only came back and its session went on, this is not called.
 */
export function sessionReplaced(): void {
  const call = current;
  if (!call) {
    return;
  }
  const seat = findSeat(call.roomId);
  const awayFor = Date.now() - call.lastOnlineAt;
  call.lastOnlineAt = Date.now();
  if (seat === 'elsewhere' || (seat === 'here' && awayFor > SEAT_KEPT_MS)) {
    // Our own seat is gone by now, so another device sits there. It keeps the call.
    seatLost(call.roomId, true);
  } else if (awayFor > RETURN_WINDOW_MS) {
    giveUp(call);
  } else {
    takeSeat(call);
  }
}

function findSeat(roomId: string): 'none' | 'here' | 'elsewhere' {
  const myId = useAuthStore.getState().user?.id;
  let isHere = false;
  for (const [id, users] of useVoiceStore.getState().voiceUsers) {
    if (myId && users.includes(myId)) {
      if (id !== roomId) {
        return 'elsewhere';
      }
      isHere = true;
    }
  }
  return isHere ? 'here' : 'none';
}

// --- Joining and leaving ---

/** Asks for a seat, or for a fresh start of its media. False if the socket is away. */
function takeSeat(call: Call): boolean {
  const isSent = wsSend(call.isDm
    ? { type: 'dm_call_accept', dmChannelId: call.roomId }
    : { type: 'voice_join', channelId: call.roomId });
  if (isSent) {
    broadcastVoiceStatus();
  }
  return isSent;
}

function takeSeatSoon(call: Call): void {
  if (current !== call || takeSeat(call)) {
    return;
  }
  const timer = setTimeout(() => takeSeatSoon(call), JOIN_RETRY_MS);
  call.stops.push(() => clearTimeout(timer));
}

/** Resolves once the call carries sound, or the server says that it will when it can. */
export async function connectCall(roomId: string, isDm = false, options: VoiceConnectOptions = {}): Promise<void> {
  if (current?.roomId === roomId && current.isDm === isDm) {
    return current.joined;
  }
  // Before anything awaits: the sidebar would show us in the old channel, too.
  if (isDm) {
    clearSpaceVoiceForDmCall();
  }
  const manager = AudioManager.getInstance();
  const releaseAudio = manager.acquireAudioSession();
  const previous = current;
  if (previous) {
    close(previous);
    previous.settle.resolve();
  }

  const store = useVoiceStore;
  // Camera, screen share and what was watched belong to the call being left.
  store.setState({
    watchingStreams: new Set(), participants: [], isCameraOn: false, isScreenSharing: false, screenShareSdr: false,
    isCallConnected: false, voiceConnectionStatus: 'connecting', connectionError: null, connectionQuality: 'unknown',
    channelVoiceBitrateKbps: isDm ? null : qualityOf(roomId),
  });
  store.getState().setSpeakingParticipants(new Set());

  const call = open(roomId, isDm, releaseAudio);
  // Inside the click, which is when a browser lets sound start.
  manager.resumeContext().catch((error: unknown) => console.warn('[voice] AudioContext resume failed:', error));
  if (!options.isSeated && (!isDm || options.keepIntent)) {
    takeSeatSoon(call);
  }
  if (early?.roomId === roomId) {
    const { events } = early;
    early = null;
    events.forEach((event) => call.media.handle(event));
  }

  const timer = setTimeout(() => call.settle.reject(new Error('The call did not connect in time')), CONNECT_TIMEOUT_MS);
  try {
    await call.joined;
  } catch (error) {
    recordVoiceFailure('voice-connect-failed', error);
    if (current === call) {
      fail(call, { isRefused: error instanceof CallRefusedError, keepsIntent: options.keepIntent === true });
    }
  } finally {
    clearTimeout(timer);
  }
}

export async function disconnectCall(): Promise<void> {
  if (current) {
    end(current);
    return;
  }
  // Nothing was joined yet, but the microphone may be open for it.
  AudioManager.getInstance().releaseInputStream();
}

/** Null while the channels of its space are not loaded, which is so right after a start. */
function qualityOf(channelId: string): number | null {
  return useSpaceStore.getState().channels?.find(({ id }) => id === channelId)?.voiceBitrateKbps ?? null;
}

function open(roomId: string, isDm: boolean, releaseAudio: () => void): Call {
  let settle!: Call['settle'];
  const joined = new Promise<void>((resolve, reject) => { settle = { resolve, reject }; });
  // Whoever waits for it hears of it; without anybody it is not an unhandled one.
  joined.catch(() => {});
  const shares = new RemoteShares((userId) => {
    const voice = useVoiceStore.getState();
    voice.unwatchStream(userId);
    voice.clearStreamVolume(userId);
    voice.clearStreamMute(userId);
    refreshParticipants();
  });
  const media = new CallMedia({
    send: (id, request) => wsSend({ type: 'voice_media', id, request }),
    loadDevice: async (routerRtpCapabilities) => {
      await prepareCalls();
      const device = await Device.factory();
      await device.load({ routerRtpCapabilities });
      return device;
    },
    startOver: () => takeSeat(call),
    onStateChange: (state) => stateChanged(call, state),
    onTracksChange: () => {
      call.watchList.update();
      refreshParticipants();
    },
    onRefused: (source) => {
      if (source === 'camera') {
        useVoiceStore.setState({ isCameraOn: false });
        broadcastVoiceStatus();
      } else if (source === 'screen') {
        endScreenShare(media);
      } else if (source === 'screen_audio') {
        screenShareAudioEnded(media);
      }
    },
    onWatchers: (source, userIds) => call.watchers.update(source, userIds),
  });
  const call: Call = {
    roomId, isDm, media, shares, releaseAudio, settle, joined,
    watchList: new WatchList(media),
    watchers: new ShareWatchers((streamWatchers) => useVoiceStore.setState({ streamWatchers })),
    lastOnlineAt: Date.now(), hasJoined: false, stops: [],
  };
  current = call;
  followStores(call);
  followNetwork(call);
  measure(call);
  setCallMedia(media);
  refreshParticipants();
  return call;
}

function stateChanged(call: Call, state: CallMediaState): void {
  if (current !== call || state === 'closed' || state === 'starting') {
    return;
  }
  const isConnected = state === 'connected';
  recordDiagnostic({ event: 'voice-state', subsystem: 'voice', level: isConnected ? 'info' : 'warning', state });
  if (isConnected) {
    call.shares.started();
  }
  if (isConnected || state === 'unavailable') {
    // Without the media program the seat is taken all the same: sound comes when it does.
    call.hasJoined = true;
    call.settle.resolve();
  }
  // One update, so that nobody sees a call that is neither connected nor on its way.
  useVoiceStore.setState({
    isCallConnected: isConnected,
    voiceConnectionStatus: isConnected ? 'connected' : 'reconnecting',
    connectionError: null,
    ...(!isConnected && { connectionQuality: 'lost' as const }),
  });
  refreshParticipants();
}

/** Lets go of everything the call holds. The stores are the caller's. */
function close(call: Call): void {
  if (current === call) {
    current = null;
    setCallMedia(null);
  }
  call.stops.forEach((stop) => stop());
  call.watchList.stop();
  call.shares.clear();
  call.watchers.clear();
  endScreenShare(call.media, { announce: false });
  call.media.close();
  SpeakingDetector.getInstance().clear();
  call.releaseAudio();
}

function end(call: Call): void {
  close(call);
  AudioManager.getInstance().releaseInputStream();
  useVoiceStore.getState().setSpeakingParticipants(new Set());
  // Together, or somebody hears the others leave as well as the call end.
  useVoiceStore.setState({
    participants: [], isCallConnected: false, voiceConnectionStatus: 'disconnected',
    isCameraOn: false, isScreenSharing: false, screenShareSdr: false,
  });
  call.settle.resolve();
  recordDiagnostic({ event: 'voice-state', subsystem: 'voice', level: 'info', state: 'disconnected' });
}

/** The call is over here, and stays selected for another try. */
function giveUp(call: Call): void {
  end(call);
  useVoiceStore.setState({ connectionError: 'network_disconnect' });
}

function fail(call: Call, { isRefused, keepsIntent }: { isRefused: boolean; keepsIntent: boolean }): void {
  if (keepsIntent && !isRefused) {
    giveUp(call);
    return;
  }
  // The server may have given a seat whose media never came.
  if (!isRefused && !call.isDm) {
    wsSend({ type: 'voice_leave' });
  }
  end(call);
  useVoiceStore.getState().leaveVoice();
  useVoiceStore.setState({ connectionError: 'connect_failed' });
}

// --- Staying in touch ---

/** Names of people who are in the call and in nothing this client has loaded. */
const asked = new Set<string>();

function refreshParticipants(): void {
  const call = current;
  if (!call) {
    return;
  }
  const participants = buildParticipants(call.media, call.roomId, call.shares);
  useVoiceStore.getState().setParticipants(participants);
  SpeakingDetector.getInstance().syncTracks(participants);
  for (const { userId, cachedUser } of participants) {
    if (!cachedUser && !asked.has(userId)) {
      asked.add(userId);
      void nameParticipant(userId);
    }
  }
}

async function nameParticipant(userId: string): Promise<void> {
  try {
    const user = await api.users.get(userId);
    const { participants, setParticipants } = useVoiceStore.getState();
    setParticipants(participants.map((participant) => (participant.userId === userId && !participant.cachedUser
      ? { ...participant, username: user.username, cachedUser: user } : participant)));
  } catch (error) {
    console.warn('[voice] Could not load who is in the call:', error);
  } finally {
    asked.delete(userId);
  }
}

function followStores(call: Call): void {
  call.stops.push(
    useVoiceStore.subscribe((state, before) => {
      if (!state.isScreenSharing && before.isScreenSharing) {
        call.watchers.clear();
      }
      if (state.voiceUsers !== before.voiceUsers || state.voiceUserStates !== before.voiceUserStates
          || state.isMuted !== before.isMuted || state.isDeafened !== before.isDeafened
          || state.isScreenSharing !== before.isScreenSharing || state.micPermissionDenied !== before.micPermissionDenied
          || state.spaceMutedUserIds !== before.spaceMutedUserIds || state.spaceDeafenedUserIds !== before.spaceDeafenedUserIds
          || state.permissionMutedUserIds !== before.permissionMutedUserIds) {
        refreshParticipants();
      }
    }),
    useSpaceStore.subscribe((state, before) => {
      const quality = state.channels !== before.channels && !call.isDm ? qualityOf(call.roomId) : null;
      if (quality !== null) {
        useVoiceStore.setState({ channelVoiceBitrateKbps: quality });
      }
      if (state.members !== before.members || state.dmChannels !== before.dmChannels) {
        refreshParticipants();
      }
    }),
  );
}

function followNetwork(call: Call): void {
  const changed = () => call.media.networkChanged();
  window.addEventListener('online', changed);
  // Android moves from Wi-Fi to mobile data without going offline in between.
  // `change` also fires for speed estimates, so only a new kind of network counts.
  const network = (navigator as Navigator & { connection?: EventTarget & { type?: string } }).connection;
  let type = network?.type;
  const typeChanged = () => {
    if (network?.type !== type) {
      type = network?.type;
      if (type !== 'none') {
        changed();
      }
    }
  };
  network?.addEventListener('change', typeChanged);
  call.stops.push(() => {
    window.removeEventListener('online', changed);
    network?.removeEventListener('change', typeChanged);
  });
}

/** How good the connection is, and whether there still is one to go back to. */
function measure(call: Call): void {
  const sample = createConnectionSampler();
  let lastTickAt = Date.now();
  let trustsSocketAt = 0;
  const timer = setInterval(() => {
    const now = Date.now();
    if (now - lastTickAt > SEAT_KEPT_MS) {
      // The computer slept. The socket still reads as open until somebody finds out that it is not.
      trustsSocketAt = now + SEAT_KEPT_MS;
    }
    lastTickAt = now;
    if (getWsConnected()) {
      if (now >= trustsSocketAt) {
        call.lastOnlineAt = now;
      }
    } else if (now - call.lastOnlineAt > RETURN_WINDOW_MS) {
      giveUp(call);
      return;
    }
    if (call.media.state !== 'connected') {
      return;
    }
    void sample(call.media).then((measured) => {
      if (current !== call || call.media.state !== 'connected') {
        return;
      }
      const quality = rateConnection(measured);
      const { setConnectionQuality } = useVoiceStore.getState();
      const myId = useAuthStore.getState().user?.id;
      setConnectionQuality(quality);
      if (myId) {
        setConnectionQuality(quality, myId);
      }
    });
  }, WATCH_MS);
  call.stops.push(() => clearInterval(timer));
}
