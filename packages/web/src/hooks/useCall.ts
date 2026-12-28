import { useEffect, useSyncExternalStore } from 'react';
import { AudioManager } from '../audio/AudioManager';
import { resolveVoiceGateConfig } from '../audio/voiceGate';
import i18n from '../i18n';
import { useAuthStore } from '../stores/authStore';
import { getStreamingLimits, useSettingsStore } from '../stores/settingsStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';
import { isAfkVoiceChannel } from '../utils/afkMove';
import { requestCameraQuality } from '../utils/camera';
import { usesCameraFacing } from '../utils/cameraSource';
import { isMissingDeviceError, mediaErrorName } from '../utils/mediaErrors';
import { effectiveScreenShareConfig, updateScreenShare } from '../utils/screenShare';
import { startScreenShareGovernor } from '../utils/screenShareGovernor';
import { switchLiveCamera } from '../utils/voiceActions';
import { recordVoiceFailure, type VoiceFailure } from '../utils/voiceDiagnostics';
import type { CallMedia } from '../voice/callMedia';
import { disconnectCall } from '../voice/callSession';
import { getCallMedia, subscribeCallMedia } from '../voice/currentCall';
import { microphoneOutgoing, microphoneQuality } from '../voice/encodings';

/**
 * Keeps what this client sends into a call in line with the settings: the microphone and
 * what silences it, the devices, and the quality of a live camera or screen share.
 * Joining and staying in a call is `voice/callSession.ts`. Used once, by the layout.
 */
export function useCall(): void {
  const media = useSyncExternalStore(subscribeCallMedia, getCallMedia);
  useVoiceGate();
  useMicrophone(media);
  useMicrophoneLoss(media);
  useCameraSettings(media);
  useScreenShareSettings(media);
  useEffect(() => () => { void disconnectCall(); }, []);
}

/** The gate sits in the long-lived microphone graph, and the settings meter reads it before a call too. */
function useVoiceGate(): void {
  const enabled = useVoiceStore((s) => s.voiceGateEnabled);
  const thresholdDb = useVoiceStore((s) => s.voiceGateThresholdDb);
  const pushToTalk = useVoiceStore((s) => s.pttActive);
  useEffect(() => {
    AudioManager.getInstance().setVoiceGate(resolveVoiceGateConfig({ enabled, thresholdDb, pushToTalk }));
  }, [enabled, thresholdDb, pushToTalk]);
}

/** The pipeline each sent microphone was made from. A new device or new processing is a new one. */
const generations = new WeakMap<MediaStreamTrack, number>();

/** Sends the current microphone of the audio pipeline, unless it is the one that is sent. */
async function sendMicrophone(media: CallMedia): Promise<void> {
  const manager = AudioManager.getInstance();
  const generation = manager.getStreamGeneration();
  const sent = media.sending('microphone');
  if (sent?.readyState === 'live' && generations.get(sent) === generation) {
    return;
  }
  const track = manager.getFreshTrack();
  if (!track) {
    return;
  }
  generations.set(track, generation);
  if (sent) {
    await media.replaceTrack('microphone', track);
    return;
  }
  try {
    await media.publish('microphone', microphoneOutgoing(track, useVoiceStore.getState().channelVoiceBitrateKbps));
  } catch (error) {
    track.stop();
    throw error;
  }
}

function useMicrophone(media: CallMedia | null): void {
  const channelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const isAfk = useSpaceStore((s) => isAfkVoiceChannel(s.spaces, channelId));
  const spaceId = useSpaceStore((s) => (channelId ? s.channelToSpaceMap.get(channelId) : undefined));
  const myId = useAuthStore((s) => s.user?.id);
  const isDenied = useVoiceStore((s) => s.micPermissionDenied);
  // What the person chose, or what the space imposes
  const isSilenced = useVoiceStore((s) => {
    const key = `${spaceId}:${myId}`;
    return s.isMuted || s.isDeafened || isAfk || s.micPermissionDenied
      || s.spaceMutedUserIds.has(key) || s.spaceDeafenedUserIds.has(key) || s.permissionMutedUserIds.has(key);
  });
  const kbps = useVoiceStore((s) => s.channelVoiceBitrateKbps);
  const deviceId = useVoiceStore((s) => s.inputDeviceId);
  const volume = useVoiceStore((s) => s.inputVolume);
  const echoCancellation = useVoiceStore((s) => s.echoCancellation);
  const noiseSuppression = useVoiceStore((s) => s.noiseSuppression);
  const autoGainControl = useVoiceStore((s) => s.autoGainControl);
  const rnnoiseEnabled = useVoiceStore((s) => s.rnnoiseEnabled);

  // First of all, and without waiting for anything.
  useEffect(() => { media?.setMuted(isSilenced); }, [media, isSilenced]);

  useEffect(() => { void media?.setQuality('microphone', microphoneQuality(kbps)); }, [media, kbps]);

  useEffect(() => {
    if (!media) {
      return;
    }
    if (isDenied) {
      void media.unpublish('microphone');
      return;
    }
    if (isSilenced) {
      // What is sent already is silent. A microphone is not opened for silence.
      return;
    }
    let isCurrent = true;
    const isStale = () => !isCurrent || getCallMedia() !== media;

    const openAndSend = async (): Promise<void> => {
      const manager = AudioManager.getInstance();
      let failure: VoiceFailure = 'voice-device-failed';
      try {
        manager.setVoiceProcessing({ echoCancellation, noiseSuppression, autoGainControl });
        await manager.setRnnoiseEnabled(rnnoiseEnabled);
        if (isStale()) {
          return;
        }
        await manager.setInputDevice(deviceId);
        if (isStale()) {
          return;
        }
        manager.setInputVolume(volume);
        failure = 'voice-track-failed';
        await sendMicrophone(media);
      } catch (error) {
        if (isStale()) {
          return;
        }
        if (mediaErrorName(error) === 'NotAllowedError') {
          // The prompt of an installed iOS app can come, and be refused, after joining.
          useVoiceStore.getState().setMicPermissionDenied(true);
          useUIStore.getState().addToast(i18n.t('voice:feedback.micDeniedListener'), 'warning');
        } else if (isMissingDeviceError(error) && deviceId !== 'default') {
          // The chosen microphone is gone. The change of the setting opens the default one.
          recordVoiceFailure('voice-device-failed', error, 'warning');
          useVoiceStore.getState().setInputDevice('default');
          useUIStore.getState().addToast(i18n.t('voice:feedback.micDisconnectedDefault'), 'warning');
        } else {
          console.error('[voice] Could not send the microphone:', error);
          recordVoiceFailure(failure, error);
        }
      }
    };

    let running = Promise.resolve();
    const request = () => { running = running.then(() => (isStale() ? undefined : openAndSend())); };
    request();
    const unsubscribe = AudioManager.getInstance().onResumed(request);
    return () => {
      isCurrent = false;
      unsubscribe();
    };
  }, [media, isDenied, isSilenced, deviceId, volume, echoCancellation, noiseSuppression, autoGainControl, rnnoiseEnabled]);
}

type MicrophoneLoss = 'micRestoreFailed' | 'micPermissionRevoked' | 'micDisconnectedDefault' | 'micDisconnected';

/** Opens a lost microphone again. Null when it is back, else what to tell the person. */
async function restoreMicrophone(media: CallMedia): Promise<MicrophoneLoss | null> {
  const deviceId = useVoiceStore.getState().inputDeviceId;
  try {
    // Whether the device is there at all, without the constraints it may be negotiated around.
    const probe = await navigator.mediaDevices.getUserMedia({
      audio: deviceId === 'default' ? true : { deviceId: { exact: deviceId } },
    });
    probe.getTracks().forEach((track) => track.stop());
  } catch (error) {
    recordVoiceFailure('voice-device-failed', error, 'warning');
    if (mediaErrorName(error) === 'NotAllowedError') {
      return 'micPermissionRevoked';
    }
    if (!isMissingDeviceError(error)) {
      return 'micRestoreFailed';
    }
    if (deviceId === 'default') {
      return 'micDisconnected';
    }
    // The change of the setting opens the default one.
    useVoiceStore.getState().setInputDevice('default');
    return 'micDisconnectedDefault';
  }
  try {
    if (getCallMedia() === media) {
      await AudioManager.getInstance().setInputDevice(deviceId);
    }
    if (getCallMedia() === media) {
      await sendMicrophone(media);
    }
    return null;
  } catch (error) {
    recordVoiceFailure('voice-device-failed', error);
    return 'micRestoreFailed';
  }
}

/**
 * The microphone that is sent comes out of the audio pipeline and never ends by itself.
 * The device behind it does, and only the pipeline sees that.
 */
function useMicrophoneLoss(media: CallMedia | null): void {
  useEffect(() => {
    if (!media) {
      return;
    }
    return AudioManager.getInstance().onInputTrackEnded(async () => {
      const loss = await restoreMicrophone(media);
      if (loss && getCallMedia() === media) {
        useUIStore.getState().addToast(i18n.t(`voice:feedback.${loss}`), 'warning');
      }
    });
  }, [media]);
}

function useCameraSettings(media: CallMedia | null): void {
  const isCameraOn = useVoiceStore((s) => s.isCameraOn);
  const cameraDeviceId = useVoiceStore((s) => s.cameraDeviceId);
  const cameraConfig = useVoiceStore((s) => s.cameraConfig);
  const limits = useSettingsStore((s) => s.streamingLimits);

  useEffect(() => {
    // A phone goes by the side the camera is on (selectCameraFacing), and
    // "automatic" never takes a live camera away.
    if (media && isCameraOn && cameraDeviceId !== null && !usesCameraFacing()
        && media.sending('camera')?.getSettings().deviceId !== cameraDeviceId) {
      void switchLiveCamera();
    }
  }, [media, isCameraOn, cameraDeviceId]);

  useEffect(() => {
    if (media && isCameraOn) {
      void requestCameraQuality(media);
    }
  }, [media, isCameraOn, cameraConfig, limits]);
}

/** One after another, so that a quick double change leaves what the controls show. */
let shareUpdates: Promise<void> = Promise.resolve();

function useScreenShareSettings(media: CallMedia | null): void {
  const isSharing = useVoiceStore((s) => s.isScreenSharing);
  const config = useVoiceStore((s) => s.screenShareConfig);
  const fpsCap = useVoiceStore((s) => s.screenShareFpsCap);
  const limits = useSettingsStore((s) => s.streamingLimits);

  useEffect(() => {
    if (!media || !isSharing) {
      return;
    }
    let isSuperseded = false;
    shareUpdates = shareUpdates.then(() => (isSuperseded ? undefined : updateScreenShare(media))).catch((error: unknown) => {
      console.warn('[voice] Could not apply the new quality to the share:', error);
      recordVoiceFailure('voice-track-failed', error);
    });
    return () => { isSuperseded = true; };
  }, [media, isSharing, config, fpsCap, limits]);

  // The cap it sets runs the effect above.
  useEffect(() => {
    if (!media || !isSharing) {
      return;
    }
    return startScreenShareGovernor(
      media,
      () => effectiveScreenShareConfig(useVoiceStore.getState().screenShareConfig, getStreamingLimits()).fps,
      (cap) => useVoiceStore.setState({ screenShareFpsCap: cap }),
    );
  }, [media, isSharing]);
}
