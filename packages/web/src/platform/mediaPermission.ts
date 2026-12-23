import { getAndroidPermissions, subscribeAndroidHost, type AndroidPermissionState } from './androidHost';

/** Android's words for a permission, in the ones a browser uses: a first denial can still be asked again. */
const FROM_ANDROID: Record<AndroidPermissionState, PermissionState> = {
  granted: 'granted', prompt: 'prompt', denied: 'prompt', blocked: 'denied',
};

/**
 * Report whether the camera or the microphone is allowed, now and on every
 * change, without opening either. In the Android app the shell answers: its
 * WebView says `prompt` even for a permission it holds, so every screen would
 * ask again. Elsewhere, a browser that cannot tell is `prompt`: the user can
 * still start the capture by hand.
 *
 * Returns the cleanup; nothing is reported after it.
 */
export function watchMediaPermission(
  name: 'camera' | 'microphone',
  report: (state: PermissionState) => void,
): () => void {
  let stopped = false;
  let stopWatching: (() => void) | null = null;

  const readAndroid = (): boolean => {
    const permissions = getAndroidPermissions();
    if (permissions) report(FROM_ANDROID[permissions[name]]);
    return permissions !== null;
  };

  if (readAndroid()) return subscribeAndroidHost(readAndroid);

  const query = async () => {
    try {
      // eslint-disable-next-line @typescript-eslint/consistent-type-assertions
      const status = await navigator.permissions.query({ name: name as PermissionName });
      if (stopped) return;
      const onChange = () => report(status.state);
      status.addEventListener('change', onChange);
      stopWatching = () => status.removeEventListener('change', onChange);
      report(status.state);
    } catch {
      // No Permissions API, or one that does not know this name.
      if (!stopped) report('prompt');
    }
  };
  void query();

  return () => {
    stopped = true;
    stopWatching?.();
  };
}
