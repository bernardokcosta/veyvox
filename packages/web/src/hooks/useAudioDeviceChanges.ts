import { useEffect } from 'react';
import i18n from '../i18n';
import { AudioManager } from '../audio/AudioManager';
import { isInVoiceRoom, useVoiceStore } from '../stores/voiceStore';
import { useUIStore } from '../stores/uiStore';
import { isAppSystemAudioSource, systemDefaultInput, userDevicesSignature } from '../utils/systemAudioSource';

const TOAST_DEBOUNCE_MS = 1000;
const TOAST_DEDUPE_WINDOW_MS = 30_000;
const HANDLER_DEBOUNCE_MS = 250;

/**
 * Audio device hot-plug handler, mounted once by AppLayout.
 *
 * On every devicechange event:
 *   (1) Prune persisted IDs that no longer exist (delegated to voiceStore). A
 *       speaker lost during a call is announced; a lost microphone already is,
 *       by the input-loss handler in useLiveKit.
 *   (2) Follow the OS default microphone when the user's chosen input is
 *       'default'. Chromium does NOT migrate an existing getUserMedia track to
 *       the new OS default — it stays bound to the device that was default at
 *       acquisition time.
 *   (3) Force re-apply setSinkId('') for output when 'default' is selected,
 *       for the same reason on the output side.
 *   (4) Toast on a *new* audioinput appearance (debounced + dedupe by groupId).
 */
export function useAudioDeviceChanges(): void {
  useEffect(() => {
    const prune = useVoiceStore.getState().pruneStaleDevices;
    let lastInputGroupIds = new Set<string>();
    const recentToastByGroup = new Map<string, number>(); // groupId -> timestamp ms
    let pendingDebounceTimer: ReturnType<typeof setTimeout> | null = null;
    // Handler-level debounce: collapses devicechange storms (BT re-pair, USB
    // hub enumeration can fire 5-10x/sec) into a single prune + reacquire pass.
    // The toast logic has its own longer debounce (TOAST_DEBOUNCE_MS) layered
    // on top so user-visible toasts collapse storms even more aggressively.
    let pendingHandlerTimer: ReturnType<typeof setTimeout> | null = null;

    // The system-audio source of a share appears and disappears with the share. It is not a
    // device change the user made, so it must not toast or re-acquire the microphone.
    let lastRealDevices: string | null = null;
    // Following the default can itself change the device list (a Bluetooth
    // headset switches profile when its microphone opens), so only a change of
    // the default entry counts.
    let lastSystemInput: string | null = null;

    const seedBaseline = async () => {
      try {
        const devices = await navigator.mediaDevices.enumerateDevices();
        lastInputGroupIds = new Set(
          devices.filter(d => d.kind === 'audioinput' && d.groupId && !isAppSystemAudioSource(d)).map(d => d.groupId)
        );
        lastRealDevices = userDevicesSignature(devices);
        lastSystemInput = JSON.stringify(systemDefaultInput(devices));
      } catch { /* enumeration may be blocked pre-permission; baseline is empty */ }
    };

    const handleNewDeviceToasts = async () => {
      try {
        const devices = await navigator.mediaDevices.enumerateDevices();
        const currentInputGroupIds = new Set(
          devices.filter(d => d.kind === 'audioinput' && d.groupId && !isAppSystemAudioSource(d)).map(d => d.groupId)
        );
        const now = Date.now();
        const newGroups: string[] = [];
        for (const gid of currentInputGroupIds) {
          if (lastInputGroupIds.has(gid)) continue;
          const lastToast = recentToastByGroup.get(gid) ?? 0;
          if (now - lastToast < TOAST_DEDUPE_WINDOW_MS) continue;
          newGroups.push(gid);
          recentToastByGroup.set(gid, now);
        }
        // GC dedupe map entries older than the window so it doesn't leak.
        for (const [gid, ts] of recentToastByGroup) {
          if (now - ts > TOAST_DEDUPE_WINDOW_MS) recentToastByGroup.delete(gid);
        }
        lastInputGroupIds = currentInputGroupIds;

        if (newGroups.length > 0) {
          const newest = devices.find(d =>
            d.kind === 'audioinput' && d.groupId && newGroups.includes(d.groupId) && d.label,
          );
          const label = newest?.label || i18n.t('common:devices.unnamedAudioInput');
          useUIStore.getState().addToast(
            i18n.t('common:devices.newAudioInput', { label }),
            'info',
            6000,
          );
        }
      } catch { /* enumeration failure is non-fatal */ }
    };

    const followSystemDefaults = async (devices: readonly MediaDeviceInfo[]) => {
      const am = AudioManager.getInstance();
      const voice = useVoiceStore.getState();
      const systemInput = systemDefaultInput(devices);
      const inputChanged = systemInput !== null && JSON.stringify(systemInput) !== lastSystemInput;
      if (inputChanged) lastSystemInput = JSON.stringify(systemInput);
      if (voice.inputDeviceId === 'default' && inputChanged) {
        try {
          if (am.hasActiveStream()) await am.reacquireDefaultInput(systemInput);
          // The last microphone was lost in this call, and one is back.
          else if (isInVoiceRoom(voice) && !voice.micPermissionDenied) await am.setInputDevice('default');
        } catch { /* AudioManager logged it; the call goes on with what it has */ }
      }
      if (voice.outputDeviceId === 'default') {
        try { await am.setOutputDevice('default'); } catch { /* setSinkId may not exist on Safari */ }
      }
    };

    const handleDeviceChange = async () => {
      let devices: MediaDeviceInfo[] = [];
      try {
        devices = await navigator.mediaDevices.enumerateDevices();
        const signature = userDevicesSignature(devices);
        if (signature === lastRealDevices) return;
        lastRealDevices = signature;
      } catch { /* enumeration failure: treat as a change, as before */ }
      const reset = await prune();
      if (reset.output && isInVoiceRoom(useVoiceStore.getState())) {
        useUIStore.getState().addToast(i18n.t('voice:feedback.outputDisconnectedDefault'), 'warning');
      }
      await followSystemDefaults(devices);
      if (pendingDebounceTimer) clearTimeout(pendingDebounceTimer);
      pendingDebounceTimer = setTimeout(() => { void handleNewDeviceToasts(); }, TOAST_DEBOUNCE_MS);
    };

    const handler = () => {
      if (pendingHandlerTimer) clearTimeout(pendingHandlerTimer);
      pendingHandlerTimer = setTimeout(() => { void handleDeviceChange(); }, HANDLER_DEBOUNCE_MS);
    };

    // Seed baseline so the first event after mount doesn't false-positive every
    // existing device as "new". Register the listener only AFTER baseline is
    // seeded so the first real event compares against a populated set.
    let listenerRegistered = false;
    let cancelled = false;
    void seedBaseline()
      .then(() => prune())
      .then(() => {
        if (cancelled) return;
        navigator.mediaDevices.addEventListener('devicechange', handler);
        listenerRegistered = true;
      });
    return () => {
      cancelled = true;
      if (pendingHandlerTimer) clearTimeout(pendingHandlerTimer);
      if (pendingDebounceTimer) clearTimeout(pendingDebounceTimer);
      if (listenerRegistered) {
        navigator.mediaDevices.removeEventListener('devicechange', handler);
      }
    };
  }, []);
}
