import { useCallback, useEffect, useState } from 'react';
import { useVoiceStore } from '../stores/voiceStore';
import { usesCameraFacing } from '../utils/cameraSource';
import { selectCameraFacing } from '../utils/voiceActions';

/**
 * One button that moves to the next camera: front and rear on a phone, each
 * device in turn elsewhere. `live` tells whether a camera is open, because the
 * list is only complete after the grant and Android announces no change then.
 */
export function useCameraSwitch(live: boolean): { canSwitch: boolean; switchCamera: () => void } {
  const [deviceIds, setDeviceIds] = useState<string[]>([]);

  useEffect(() => {
    const mediaDevices = typeof navigator === 'undefined' ? undefined : navigator.mediaDevices;
    if (!mediaDevices?.enumerateDevices) return;
    let cancelled = false;
    const refresh = async () => {
      let ids: string[] = [];
      try {
        const devices = await mediaDevices.enumerateDevices();
        ids = [...new Set(devices.filter((d) => d.kind === 'videoinput' && d.deviceId).map((d) => d.deviceId))];
      } catch {
        // No list, no switch: the camera that opens is the only one offered.
      }
      if (!cancelled) setDeviceIds(ids);
    };
    const onChange = () => { void refresh(); };
    onChange();
    mediaDevices.addEventListener?.('devicechange', onChange);
    return () => {
      cancelled = true;
      mediaDevices.removeEventListener?.('devicechange', onChange);
    };
  }, [live]);

  const switchCamera = useCallback(() => {
    const { cameraFacing, cameraDeviceId, setCameraDeviceId } = useVoiceStore.getState();
    if (usesCameraFacing()) {
      void selectCameraFacing(cameraFacing === 'user' ? 'environment' : 'user');
      return;
    }
    const current = cameraDeviceId ? deviceIds.indexOf(cameraDeviceId) : 0;
    setCameraDeviceId(deviceIds[(current + 1) % deviceIds.length] ?? null);
  }, [deviceIds]);

  return { canSwitch: deviceIds.length > 1, switchCamera };
}
