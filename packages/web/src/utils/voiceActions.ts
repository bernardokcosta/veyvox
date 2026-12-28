import type { CallMedia } from '../voice/callMedia';
import { getCallMedia } from '../voice/currentCall';
import i18n from '../i18n';
import { useVoiceStore, type ActiveDmCall } from '../stores/voiceStore';
import { useUIStore } from '../stores/uiStore';
import { wsSend } from '../hooks/useWebSocket';
import { useSpaceStore } from '../stores/spaceStore';
import { useAuthStore } from '../stores/authStore';
import { broadcastVoiceStatus, preArmMicrophone } from './voice';
import { sendDmCallEnd } from './dmCall';
import { stopScreenShare } from './screenShare';
import { publishCamera, switchCamera } from './camera';
import { describeCameraProblem, openCameraPreview, type CameraFacing } from './cameraSource';
import { isMissingDeviceError, mediaErrorName } from './mediaErrors';
import { recordVoiceFailure } from './voiceDiagnostics';
import { getAndroidPermissions } from '../platform/androidHost';
import { openScreenShareSetup } from '../stores/screenShareSetupStore';
import { isAfkVoiceChannel } from './afkMove';

/**
 * Toggle mute. Respects space-mute/deafen guards.
 * Extracted from VoiceControlBar so keybinds and buttons share the same logic.
 */
export function handleMuteAction(isSpaceMuted: boolean, isSpaceDeafened: boolean): void {
  if (isSpaceMuted || isSpaceDeafened || getSpaceEnforcementState().isSpaceMuted) return;
  useVoiceStore.getState().toggleMic();
  broadcastVoiceStatus();
}

/**
 * Toggle deafen. Respects space-deafen guard.
 */
export function handleDeafenAction(isSpaceDeafened: boolean): void {
  if (isSpaceDeafened) return;
  useVoiceStore.getState().toggleDeafen();
  broadcastVoiceStatus();
}

/**
 * The space mute and deafen a moderator holds on the user in the voice
 * channel they are in. Both false outside a voice channel (a DM call).
 */
export function getSpaceEnforcementState(): { isSpaceMuted: boolean; isSpaceDeafened: boolean } {
  const { currentVoiceChannelId, spaceMutedUserIds, spaceDeafenedUserIds, permissionMutedUserIds } = useVoiceStore.getState();
  if (!currentVoiceChannelId) return { isSpaceMuted: false, isSpaceDeafened: false };
  const myId = useAuthStore.getState().user?.id;
  const spaceId = useSpaceStore.getState().channelToSpaceMap.get(currentVoiceChannelId);
  const spaceKey = spaceId && myId ? `${spaceId}:${myId}` : '';
  return {
    isSpaceMuted: spaceMutedUserIds.has(spaceKey) || permissionMutedUserIds.has(spaceKey)
      || isAfkVoiceChannel(useSpaceStore.getState().spaces, currentVoiceChannelId),
    isSpaceDeafened: spaceDeafenedUserIds.has(spaceKey),
  };
}

/**
 * Toggle mute from a control that does not track the space restrictions
 * itself (the mobile call screens, the keybinds): the same path as the
 * desktop control bar, broadcast included.
 */
export function toggleMuteFromControl(): void {
  const { isSpaceMuted, isSpaceDeafened } = getSpaceEnforcementState();
  handleMuteAction(isSpaceMuted, isSpaceDeafened);
}

/** Toggle deafen from a control that does not track the space restrictions itself. */
export function toggleDeafenFromControl(): void {
  handleDeafenAction(getSpaceEnforcementState().isSpaceDeafened);
}

/**
 * Toggle camera. Requires a call. Sole canonical camera-toggle path —
 * the voice-bar button, mobile button, and keybind all funnel through here.
 */
export async function handleCameraAction(): Promise<void> {
  // A camera may take seconds to open; an impatient second tap is not "off".
  if (cameraStarting) return;
  return queueCamera(async () => {
    const media = getCallMedia();
    if (!media) return;
    if (useVoiceStore.getState().isCameraOn) turnCameraOff(media);
    else await turnCameraOn(media);
  });
}

let cameraStarting = false;
let cameraQueue: Promise<void> = Promise.resolve();

/** Turning the camera on, off and around must not overlap. */
function queueCamera(run: () => Promise<void>): Promise<void> {
  const result = cameraQueue.then(run);
  cameraQueue = result.catch(() => {});
  return result;
}

async function turnCameraOn(media: CallMedia): Promise<void> {
  cameraStarting = true;
  try {
    const track = await publishCamera(media);
    // The call was left, or the server took the camera back, while it opened.
    if (getCallMedia() !== media || media.sending('camera') !== track) return;
    watchForLoss(media, track);
    useVoiceStore.setState({ isCameraOn: true });
    broadcastVoiceStatus();
  } catch (err) {
    console.error('[voiceActions] Failed to turn the camera on:', err);
    reportCameraProblem(err);
  } finally {
    cameraStarting = false;
  }
}

function turnCameraOff(media: CallMedia): void {
  void media.unpublish('camera');
  useVoiceStore.setState({ isCameraOn: false });
  broadcastVoiceStatus();
}

/**
 * A capture ends by itself, unlike with `stop()`, when the camera is unplugged or its
 * permission is taken away. Opening it once more tells which.
 */
function watchForLoss(media: CallMedia, track: MediaStreamTrack): void {
  const isStillSent = () => getCallMedia() === media && media.sending('camera') === track;
  track.addEventListener('ended', async () => {
    if (!isStillSent()) return;
    let copy: 'cameraUnavailable' | 'cameraPermissionRevoked' | 'cameraDisconnected' = 'cameraUnavailable';
    try {
      (await openCameraPreview()).getTracks().forEach((probe) => probe.stop());
    } catch (err) {
      if (mediaErrorName(err) === 'NotAllowedError') copy = 'cameraPermissionRevoked';
      else if (isMissingDeviceError(err)) copy = 'cameraDisconnected';
    }
    // The question may have been on the screen for a while.
    if (!isStillSent()) return;
    turnCameraOff(media);
    useUIStore.getState().addToast(i18n.t(`voice:feedback.${copy}`), 'warning');
  });
}

/**
 * Moves the live camera to the device chosen in the settings. When that one does not
 * open, the setting goes back to the one that is live.
 */
export function switchLiveCamera(): Promise<void> {
  return queueCamera(async () => {
    const media = getCallMedia();
    const before = media?.sending('camera')?.getSettings().deviceId ?? null;
    const target = useVoiceStore.getState().cameraDeviceId;
    if (!media || !useVoiceStore.getState().isCameraOn || before === target) return;
    try {
      watchForLoss(media, await switchCamera(media));
    } catch (err) {
      console.error('[voiceActions] Failed to switch cameras:', err);
      recordVoiceFailure('voice-device-failed', err);
      if (getCallMedia() !== media) return;
      if (media.sending('camera')?.readyState !== 'live') turnCameraOff(media);
      else if (useVoiceStore.getState().cameraDeviceId === target) useVoiceStore.getState().setCameraDeviceId(before);
      useUIStore.getState().addToast(i18n.t('voice:feedback.cameraSwitchFailed'), 'warning');
    }
  });
}

function reportCameraProblem(err: unknown): void {
  const problem = describeCameraProblem(err);
  // The shell explains a permission only its settings can restore, with a way there.
  if (problem === 'denied' && getAndroidPermissions()?.camera === 'blocked') return;
  const text = problem === 'denied' ? i18n.t('voice:joinSheet.cameraDenied')
    : problem === 'failed' ? i18n.t('voice:feedback.cameraUnavailable')
      : i18n.t(`voice:joinSheet.previewError.${problem}`);
  useUIStore.getState().addToast(text, 'warning');
}

/**
 * Choose the front or the rear camera of a phone, moving a live camera to it.
 * When the other one does not open, the camera goes back to the one it had.
 */
export function selectCameraFacing(facing: CameraFacing): Promise<void> {
  return queueCamera(async () => {
    const previous = useVoiceStore.getState().cameraFacing;
    if (previous === facing) return;
    useVoiceStore.setState({ cameraFacing: facing });
    const media = getCallMedia();
    if (!media || !useVoiceStore.getState().isCameraOn) return;
    try {
      watchForLoss(media, await switchCamera(media));
    } catch (err) {
      console.error('[voiceActions] Failed to switch cameras:', err);
      useVoiceStore.setState({ cameraFacing: previous });
      useUIStore.getState().addToast(i18n.t('voice:feedback.cameraSwitchFailed'), 'warning');
      try {
        watchForLoss(media, await switchCamera(media));
      } catch {
        turnCameraOff(media);
      }
    }
  });
}

/**
 * Screen-share button/keybind action. Idle → opens the setup screen (source +
 * quality, then "Start stream"); live → stops the share. Starting never happens
 * here: every share is staged and published from ScreenShareSetup.
 * Note: stopScreenShare manages voiceStore.isScreenSharing and broadcasts the
 * new voice status itself, so neither is repeated here.
 */
export function handleScreenShareAction(): void {
  const media = getCallMedia();
  if (!media) return;
  if (!useVoiceStore.getState().isScreenSharing) {
    openScreenShareSetup();
    return;
  }
  stopScreenShare(media);
}

/**
 * The DM call slots a new call would collide with. A client holds at most one
 * DM call at a time, ringing in either direction or connected; the server
 * keys the ringing room by DM, so starting while any slot is taken would
 * open a second room.
 */
export type DmCallSlots = Pick<ReturnType<typeof useVoiceStore.getState>, 'outgoingCall' | 'incomingCall' | 'activeDmCall' | 'pendingDmCancels'>;

/**
 * Whether a new DM call may be started. The one rule every call button reads,
 * so the desktop and mobile headers cannot drift. Also checks for a pending
 * end of a previous call in that same DM.
 */
export function canStartDmCall(state: DmCallSlots, dmChannelId: string | null | undefined): boolean {
  return state.outgoingCall === null && state.incomingCall === null && state.activeDmCall === null
    && (!dmChannelId || !state.pendingDmCancels.has(dmChannelId));
}

/** What a call button asks for besides the call itself. */
export interface DmCallOptions {
  /** A video call: the camera goes on once the call has connected. */
  withCamera?: boolean;
}

/**
 * Ring the other members of the native `dmChannelId`. Returns false when
 * `canStartDmCall` refuses. The microphone is armed here, inside the tap, as
 * `joinVoiceChannel` does (`preArmMicrophone`).
 */
export function startDmCall(dmChannelId: string, options: DmCallOptions = {}): boolean {
  const voice = useVoiceStore.getState();
  if (!canStartDmCall(voice, dmChannelId)) return false;
  if (!wsSend({ type: 'dm_call_start', dmChannelId })) return false;
  preArmMicrophone();
  voice.setOutgoingCall({ dmChannelId, withCamera: options.withCamera === true });
  return true;
}

/**
 * Whether `dmChannelId` has a call with someone in it, as the DM's instance
 * reports it through `voice_state_update` and the `ready` voice states. A
 * member who is not in that call joins it rather than starting another
 * (`joinDmCall`). A call that is still ringing has nobody in it yet; starting
 * one there joins it on the server instead.
 */
export function isDmCallRunning(state: Pick<ReturnType<typeof useVoiceStore.getState>, 'voiceUsers'>, dmChannelId: string): boolean {
  return (state.voiceUsers.get(dmChannelId)?.length ?? 0) > 0;
}

/**
 * Start the media of the call the client just entered, within the click (iOS
 * needs the gesture for audio), and turn the camera on once connected when
 * the call was asked for with it.
 */
function connectToDmCall(call: ActiveDmCall, withCamera: boolean): void {
  const { connectFn } = useVoiceStore.getState();
  if (!connectFn) return;
  const revision = useAuthStore.getState().sessionRevision;
  connectFn(call.dmChannelId, true)
    .then(() => {
      if (withCamera && revision === useAuthStore.getState().sessionRevision && useVoiceStore.getState().activeDmCall === call) return turnCameraOnInDmCall(call.dmChannelId);
      return undefined;
    })
    .catch((err: unknown) => {
      console.error('[voiceActions] DM call connect failed:', err);
    });
}

/**
 * Join the call already running in `dmChannelId`, the same way accepting its
 * ring does: the call becomes active here at once and its sound starts within
 * the click. Returns false, sending nothing, when `canStartDmCall` refuses.
 */
export function joinDmCall(dmChannelId: string, options: DmCallOptions = {}): boolean {
  const voice = useVoiceStore.getState();
  if (!canStartDmCall(voice, dmChannelId)) return false;
  if (!wsSend({ type: 'dm_call_accept', dmChannelId })) return false;
  preArmMicrophone();
  const call: ActiveDmCall = { dmChannelId };
  voice.setActiveDmCall(call);
  connectToDmCall(call, options.withCamera === true);
  return true;
}

/**
 * Answer the call ringing in. The call becomes active at once, without
 * waiting for `dm_call_accepted` (that event races with the connect's async
 * AudioContext resume). The microphone is armed and
 * the sound starts within the tap. Returns false when nothing rings.
 */
export function acceptIncomingDmCall(): boolean {
  const voice = useVoiceStore.getState();
  const incoming = voice.incomingCall;
  if (!incoming || voice.pendingDmCancels.has(incoming.dmChannelId)) return false;
  if (!wsSend({ type: 'dm_call_accept', dmChannelId: incoming.dmChannelId })) return false;
  preArmMicrophone();
  const call: ActiveDmCall = { dmChannelId: incoming.dmChannelId };
  voice.setIncomingCall(null);
  voice.setActiveDmCall(call);
  connectToDmCall(call, false);
  return true;
}

/**
 * Turn the camera on in the DM call `roomKey` names, once it is connected.
 * Does nothing when the client has left that call by then, or the camera is
 * already on.
 */
export async function turnCameraOnInDmCall(roomKey: string): Promise<void> {
  const { activeDmCall, isCameraOn } = useVoiceStore.getState();
  if (!activeDmCall || activeDmCall.dmChannelId !== roomKey || isCameraOn) return;
  if (!getCallMedia()) return;
  await handleCameraAction();
}

/**
 * Stop ringing `dmChannelId` before anyone answered. A call this client
 * placed is hosted on the DM's own instance, so the end goes there. Returns
 * false, sending nothing, when the outgoing call belongs to another DM or
 * there is none.
 */
export function cancelOutgoingDmCall(dmChannelId: string): boolean {
  const voice = useVoiceStore.getState();
  if (voice.outgoingCall?.dmChannelId !== dmChannelId || !voice.abandonOutgoingCall(voice.outgoingCall)) return false;
  sendDmCallEnd({ dmChannelId });
  return true;
}

/**
 * Connect again to the voice the client kept after it gave up
 * reconnecting: the DM call, or the voice channel. The Retry action of the
 * sidebar and the mobile mini bar. When it fails the call stays selected, so
 * Retry stays too.
 */
export function reconnectVoice(): void {
  const { connectFn, activeDmCall, currentVoiceChannelId } = useVoiceStore.getState();
  if (!connectFn) return;
  if (activeDmCall) void connectFn(activeDmCall.dmChannelId, true, { keepIntent: true });
  else if (currentVoiceChannelId) void connectFn(currentVoiceChannelId, false, { keepIntent: true });
}

/**
 * Take one stream tile fullscreen, or bring it back out.
 *
 * Reuses the voice fullscreen the control bar toggles: the tile is focused
 * and `voiceFullscreen` is set, and MainContent's effect enters the browser
 * Fullscreen API on the voice container. When that tile is already the
 * focused one in fullscreen, fullscreen is left and the focus is kept, so
 * the viewer lands back on the same stream in the docked layout.
 *
 * `tileKey` is the grid tile key (`${identity}:stream`), the same value
 * `focusedParticipantId` holds.
 */
export function toggleStreamFullscreen(tileKey: string): void {
  const { voiceFullscreen, setVoiceFullscreen } = useUIStore.getState();
  const { focusedParticipantId, setFocusedParticipant } = useVoiceStore.getState();

  if (voiceFullscreen && focusedParticipantId === tileKey) {
    setVoiceFullscreen(false);
    return;
  }

  setFocusedParticipant(tileKey);
  setVoiceFullscreen(true);
}

/**
 * Disconnect from voice. Handles DM call teardown and fullscreen exit.
 */
export function handleDisconnectAction(): void {
  const voice = useVoiceStore.getState();
  const { activeDmCall, currentVoiceChannelId, disconnectFn } = voice;

  if (activeDmCall) {
    sendDmCallEnd(activeDmCall);
    voice.setActiveDmCall(null);
  } else if (currentVoiceChannelId) {
    wsSend({ type: 'voice_leave' });
    voice.leaveVoice();
  }

  if (disconnectFn) disconnectFn();

  // Exit fullscreen if active
  const voiceFullscreen = useUIStore.getState().voiceFullscreen;
  if (voiceFullscreen) {
    useUIStore.getState().setVoiceFullscreen(false);
    if (document.fullscreenElement) {
      document.exitFullscreen().catch(() => {});
    }
  }
}
