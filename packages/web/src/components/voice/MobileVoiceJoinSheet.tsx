import { useState, useEffect, useCallback, useMemo, useRef } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation, Trans } from 'react-i18next';
import { useVoiceStore } from '../../stores/voiceStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useDragToClose } from '../../hooks/useDragToClose';
import { VoiceUserRow } from './VoiceUserRow';
import { CameraSwitchIcon } from './CameraSwitchIcon';
import { useBackLayer } from '../../hooks/useBackLayer';
import { useCameraSwitch } from '../../hooks/useCameraSwitch';
import { describeCameraProblem, isCameraMirrored, openCameraPreview } from '../../utils/cameraSource';
import { isPermissionMutedIn, isVoiceFlagIn } from '../../utils/permissionMute';
import { watchMediaPermission } from '../../platform/mediaPermission';

/**
 * Permission state for the in-sheet camera preview. Mirrors the smaller
 * version of the state machine in `VideoSection.tsx` — but pre-join we treat
 * `denied` and `hard-blocked` the same (single retry path; user can still join
 * voice without preview).
 */
type CameraPermState = 'unknown' | 'granted' | 'prompt' | 'denied';

interface MobileVoiceJoinSheetProps {
  channelId: string;
  channelName: string;
  spaceId: string;
  onClose: () => void;
  onJoin: (channelId: string, preMuted: boolean) => void;
}

export function MobileVoiceJoinSheet({
  channelId,
  channelName,
  spaceId,
  onClose,
  onJoin,
}: MobileVoiceJoinSheetProps) {
  const { t } = useTranslation(['voice', 'common']);
  const [preMuted, setPreMuted] = useState(false);
  const [visible, setVisible] = useState(false);

  const voiceUsers = useVoiceStore((s) => s.voiceUsers);
  const voiceUserStates = useVoiceStore((s) => s.voiceUserStates);
  const currentVoiceChannelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const spaceMutedUserIds = useVoiceStore((s) => s.spaceMutedUserIds);
  const spaceDeafenedUserIds = useVoiceStore((s) => s.spaceDeafenedUserIds);
  const permissionMutedUserIds = useVoiceStore((s) => s.permissionMutedUserIds);
  const speakingUserIds = useVoiceStore((s) => s.speakingUserIds);
  const cameraDeviceId = useVoiceStore((s) => s.cameraDeviceId);
  const cameraFacing = useVoiceStore((s) => s.cameraFacing);

  const members = useSpaceStore((s) => s.members);
  const channels = useSpaceStore((s) => s.channels);

  // ── Camera preview state (pre-join) ─────────────────────────────────────
  // Mirrors `VideoSection.tsx`'s explicit-gesture pattern. We never fire
  // getUserMedia on mount — only on user-tap of the "Enable preview" CTA or
  // switching cameras while the preview is already active. The preview is hard-
  // bound to the sheet lifecycle: closing the sheet (any path: backdrop tap,
  // close button, Join, channel-switch) stops the stream and releases the LED.
  const [permState, setPermState] = useState<CameraPermState>('unknown');
  const [previewActive, setPreviewActive] = useState(false);
  const [previewLive, setPreviewLive] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const { canSwitch, switchCamera } = useCameraSwitch(previewLive);
  const previewVideoRef = useRef<HTMLVideoElement>(null);
  const previewStreamRef = useRef<MediaStream | null>(null);
  const startGenRef = useRef(0);
  const mountedRef = useRef(true);

  useBackLayer(true, onClose);

  // Stop the active preview stream (releases the camera LED). macOS holds the
  // LED on for ~2s after release (hardware debounce).
  const stopPreview = useCallback(() => {
    setPreviewLive(false);
    if (previewStreamRef.current) {
      previewStreamRef.current.getTracks().forEach((t) => t.stop());
      previewStreamRef.current = null;
    }
    const videoEl = previewVideoRef.current;
    if (videoEl && videoEl.srcObject instanceof MediaStream) {
      videoEl.srcObject = null;
    }
  }, []);

  // Trigger slide-up animation on mount
  useEffect(() => {
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        setVisible(true);
      });
    });
  }, []);

  // Passive: getUserMedia is gated behind explicit user gestures only.
  useEffect(() => {
    mountedRef.current = true;
    const stopWatching = watchMediaPermission('camera', setPermState);
    return () => {
      mountedRef.current = false;
      stopWatching();
    };
  }, []);

  // Hard cleanup: when the sheet unmounts (any close path), stop the stream
  // and release the camera. This is the single source of truth for "camera
  // off when sheet closes" — every close handler funnels through unmount via
  // the parent removing the component.
  useEffect(() => {
    return () => {
      startGenRef.current += 1;
      stopPreview();
    };
  }, [stopPreview]);

  // Tab-visibility cleanup: release LED when tab is hidden. Spec choice (same
  // as VideoSection): no auto-resume — user must re-tap to re-arm.
  useEffect(() => {
    const onVisibility = () => {
      if (document.visibilityState === 'hidden' && previewActive) {
        startGenRef.current += 1;
        stopPreview();
        setPreviewActive(false);
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => document.removeEventListener('visibilitychange', onVisibility);
  }, [previewActive, stopPreview]);

  // Every preview goes through here: the tap that starts it, a retry and a
  // switch to the other camera. The latest call wins.
  const openPreview = useCallback(async () => {
    const gen = ++startGenRef.current;
    stopPreview();
    setPreviewError(null);
    setPreviewActive(true);
    try {
      const stream = await openCameraPreview();
      if (gen !== startGenRef.current || !mountedRef.current) {
        stream.getTracks().forEach((t) => t.stop());
        return;
      }
      previewStreamRef.current = stream;
      const videoEl = previewVideoRef.current;
      if (videoEl) {
        videoEl.srcObject = stream;
        videoEl.play().catch(() => {});
      }
      setPreviewLive(true);
      setPermState('granted');
    } catch (err) {
      if (gen !== startGenRef.current || !mountedRef.current) return;
      const problem = describeCameraProblem(err);
      if (problem === 'denied') {
        setPermState('denied');
        setPreviewActive(false);
      } else {
        setPreviewError(t(`voice:joinSheet.previewError.${problem}`));
      }
    }
  }, [stopPreview, t]);

  const shownCameraRef = useRef({ cameraDeviceId, cameraFacing });
  useEffect(() => {
    const shown = shownCameraRef.current;
    shownCameraRef.current = { cameraDeviceId, cameraFacing };
    if (shown.cameraDeviceId === cameraDeviceId && shown.cameraFacing === cameraFacing) return;
    if (previewActive) void openPreview();
  }, [cameraDeviceId, cameraFacing, previewActive, openPreview]);

  const userIds = useMemo(() => voiceUsers.get(channelId) || [], [voiceUsers, channelId]);

  const userCount = userIds.length;
  const userCountLabel = t('voice:joinSheet.peopleInVoice', { count: userCount });

  // Determine if switching channels
  const isSwitching = currentVoiceChannelId !== null && currentVoiceChannelId !== channelId;
  const currentChannelName = useMemo(() => {
    if (!currentVoiceChannelId) return '';
    const ch = channels.find((c) => c.id === currentVoiceChannelId);
    return ch?.name || '';
  }, [currentVoiceChannelId, channels]);

  const handleJoin = useCallback(() => {
    onJoin(channelId, preMuted);
  }, [channelId, preMuted, onJoin]);

  const handleBackdropClick = useCallback(() => {
    onClose();
  }, [onClose]);

  // Drag-down-to-close. The handle + header region owns the gesture; touches
  // on the camera tile / user list / action bar are unaffected so internal
  // scrolling and button taps still work.
  // `hasInteracted` stays true after the first touchstart so we never re-
  // apply the open-animation classes (`translate-y-full → translate-y-0`)
  // mid-drag or mid-close — those classes would otherwise fight the inline
  // transform the hook drives.
  const {
    sheetStyle: dragStyle,
    handleProps: dragHandleProps,
    hasInteracted,
  } = useDragToClose({ onClose });

  const stopPreviewFromUser = useCallback(() => {
    startGenRef.current += 1;
    stopPreview();
    setPreviewActive(false);
    setPreviewError(null);
  }, [stopPreview]);

  return createPortal(
    <>
      {/* Backdrop */}
      <div
        className="fixed inset-0 bg-black/50 z-50"
        onClick={handleBackdropClick}
      />

      {/* Sheet container.
          Open animation: when `visible` is false we sit at translateY(100%);
          flipping it true triggers the existing 300 ms slide-in.
          Drag-to-close: while the user drags, `dragStyle.transform` overrides
          the open transform with the live finger offset. Releasing past the
          threshold extends the offset to off-screen and calls `onClose`. */}
      <div
        className={`glass-bubble fixed bottom-0 left-0 right-0 z-50 rounded-t-2xl ${
          hasInteracted
            ? ''
            : `transition-transform duration-300 ease-out ${visible ? 'translate-y-0' : 'translate-y-full'}`
        }`}
        style={{
          paddingBottom: 'var(--safe-bottom)',
          ...dragStyle,
        }}
      >
        {/* Drag handle + header — both belong to the drag-to-close region.
            The user can grab the visible pill OR the title row to drag down. */}
        <div {...dragHandleProps} className="touch-none">
          <div className="w-10 h-1 rounded-full bg-tint/20 mx-auto mt-3 mb-4" />

          {/* Header */}
          <div className="flex items-center justify-between px-5 mb-2">
            <h2 className="text-base font-bold text-txt-primary truncate">{channelName}</h2>
          </div>
        </div>

        {/* User count */}
        {userCount > 0 && (
          <p className="text-sm text-txt-tertiary px-5 mb-3">{userCountLabel}</p>
        )}

        {/* Channel switch warning */}
        {isSwitching && (
          <div className="mx-5 mb-3 px-3 py-2 rounded-lg bg-accent-amber/10 text-accent-amber text-xs">
            <Trans
              t={t}
              i18nKey="voice:joinSheet.switchNotice"
              values={{ current: currentChannelName, target: channelName }}
              components={{ current: <span className="font-semibold" />, target: <span className="font-semibold" /> }}
            />
          </div>
        )}

        {/* Camera preview tile (pre-join) */}
        <div className="px-5 mb-3">
          <div className="rounded-xl bg-surface-base overflow-hidden relative aspect-video">
            <video
              ref={previewVideoRef}
              muted
              playsInline
              autoPlay
              className={`absolute inset-0 w-full h-full object-cover ${previewActive && !previewError ? '' : 'invisible'}`}
              style={isCameraMirrored(cameraFacing) ? { transform: 'scaleX(-1)' } : undefined}
            />

            {/* Dormant / prompt state — tap to enable */}
            {!previewActive && !previewError && permState !== 'denied' && (
              <button
                type="button"
                onClick={() => { void openPreview(); }}
                className="absolute inset-0 flex flex-col items-center justify-center text-txt-tertiary active:bg-tint/[0.03] transition-colors"
                aria-label={t('voice:joinSheet.enablePreview')}
              >
                <svg width="32" height="32" viewBox="0 0 24 24" fill="currentColor" className="mb-1.5">
                  <path d="M17 10.5V7a1 1 0 00-1-1H4a1 1 0 00-1 1v10a1 1 0 001 1h12a1 1 0 001-1v-3.5l4 4v-11l-4 4z" />
                </svg>
                <span className="text-xs">
                  {permState === 'unknown' ? t('voice:joinSheet.checkingCamera') : t('voice:joinSheet.tapToPreview')}
                </span>
              </button>
            )}

            {/* Denied state */}
            {!previewActive && !previewError && permState === 'denied' && (
              <div className="absolute inset-0 flex flex-col items-center justify-center text-txt-tertiary px-6 text-center gap-2">
                <span className="text-xs">{t('voice:joinSheet.cameraDenied')}</span>
                <button
                  type="button"
                  onClick={() => { void openPreview(); }}
                  className="text-[11px] px-3 py-1.5 touch:min-h-10 rounded-md bg-surface-elevated text-txt-secondary"
                >
                  {t('common:actions.tryAgain')}
                </button>
              </div>
            )}

            {/* Error state */}
            {previewError && (
              <div className="absolute inset-0 flex flex-col items-center justify-center text-txt-tertiary px-6 text-center gap-2 bg-surface-base/90">
                <span className="text-xs">{previewError}</span>
                <button
                  type="button"
                  onClick={() => { void openPreview(); }}
                  className="text-[11px] px-3 py-1.5 touch:min-h-10 rounded-md bg-surface-elevated text-txt-secondary"
                >
                  {t('common:actions.tryAgain')}
                </button>
              </div>
            )}

            {/* Stop preview pill — visible while running */}
            {previewActive && !previewError && (
              <button
                type="button"
                onClick={stopPreviewFromUser}
                className="absolute top-2 right-2 min-h-[40px] rounded-full bg-black/60 text-white/90 text-xs px-3.5"
              >
                {t('voice:joinSheet.stopPreview')}
              </button>
            )}

            {previewActive && canSwitch && (
              <button
                type="button"
                onClick={switchCamera}
                aria-label={t('voice:camera.switch')}
                className="absolute bottom-2 right-2 w-12 h-12 rounded-full bg-black/60 text-white flex items-center justify-center active:scale-95 transition-transform"
              >
                <CameraSwitchIcon className="w-6 h-6" />
              </button>
            )}
          </div>
        </div>

        {/* User list */}
        {userCount > 0 && (
          <div className="max-h-40 overflow-y-auto px-5 mb-4">
            <div className="space-y-1">
              {userIds.map((userId) => {
                const member = members.find((m) => m.userId === userId);
                const displayName =
                  member?.user.displayName ?? member?.user.username ?? userId;
                const avatar = member?.user.avatar ?? null;
                const avatarColor = member?.user.avatarColor;
                const wsStatus = voiceUserStates.get(userId);
                const isMuted = wsStatus?.isMuted ?? false;
                const isDeafened = wsStatus?.isDeafened ?? false;
                const isCameraOn = wsStatus?.isCameraOn ?? false;
                const isScreenSharing = wsStatus?.isScreenSharing ?? false;
                const isSpaceMuted = isVoiceFlagIn(spaceMutedUserIds, spaceId, userId, channelId);
                const isSpaceDeafened = isVoiceFlagIn(spaceDeafenedUserIds, spaceId, userId, channelId);
                const isPermMuted = isPermissionMutedIn(permissionMutedUserIds, spaceId, userId, channelId);

                return (
                  <div key={userId} className="py-1.5 rounded-lg">
                    <VoiceUserRow
                      userId={userId}
                      displayName={displayName}
                      avatar={avatar}
                      avatarColor={avatarColor ?? undefined}
                      isBot={member?.user.isBot === true}
                      isMuted={isMuted}
                      isDeafened={isDeafened}
                      isCameraOn={isCameraOn}
                      isScreenSharing={isScreenSharing}
                      gameName={wsStatus?.game?.name}
                      isServerMuted={isSpaceMuted}
                      isServerDeafened={isSpaceDeafened}
                      isPermissionMuted={isPermMuted}
                      isSpeaking={speakingUserIds.has(userId)}
                    />
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {/* Empty state */}
        {userCount === 0 && (
          <div className="px-5 mb-4 py-3 text-center">
            <p className="text-sm text-txt-tertiary">{t('voice:joinSheet.empty.title')}</p>
            <p className="text-xs text-txt-faint mt-1">{t('voice:joinSheet.empty.hint')}</p>
          </div>
        )}

        {/* Bottom action bar */}
        <div className="flex items-center justify-between px-6 py-4">
          {/* Mic toggle */}
          <button
            onClick={() => setPreMuted(!preMuted)}
            className="w-12 h-12 bg-surface-elevated rounded-full flex items-center justify-center text-txt-secondary active:scale-95 transition-transform"
            aria-label={preMuted ? t('voice:joinSheet.unmuteMicrophone') : t('voice:joinSheet.muteMicrophone')}
          >
            {preMuted ? (
              /* Mic off icon */
              <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor" className="text-txt-danger">
                <path d="M12 14c1.66 0 3-1.34 3-3V5c0-1.66-1.34-3-3-3S9 3.34 9 5v6c0 1.66 1.34 3 3 3z" />
                <path d="M17 11c0 2.76-2.24 5-5 5s-5-2.24-5-5H5c0 3.53 2.61 6.43 6 6.92V21h2v-3.08c3.39-.49 6-3.39 6-6.92h-2z" />
                <line x1="3" y1="3" x2="21" y2="21" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" />
              </svg>
            ) : (
              /* Mic on icon */
              <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor" className="text-txt-primary">
                <path d="M12 14c1.66 0 3-1.34 3-3V5c0-1.66-1.34-3-3-3S9 3.34 9 5v6c0 1.66 1.34 3 3 3z" />
                <path d="M17 11c0 2.76-2.24 5-5 5s-5-2.24-5-5H5c0 3.53 2.61 6.43 6 6.92V21h2v-3.08c3.39-.49 6-3.39 6-6.92h-2z" />
              </svg>
            )}
          </button>

          {/* Join Voice button */}
          <button
            onClick={handleJoin}
            className="bg-accent-mint text-on-accent font-semibold rounded-full px-8 py-3 active:scale-95 transition-transform"
          >
            {isSwitching ? t('voice:joinSheet.switchChannel') : t('voice:joinSheet.join')}
          </button>

          {/* Close button */}
          <button
            onClick={onClose}
            className="w-12 h-12 bg-surface-elevated rounded-full flex items-center justify-center text-txt-secondary active:scale-95 transition-transform"
            aria-label={t('common:actions.close')}
          >
            <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round" strokeLinejoin="round">
              <path d="M6 18L18 6M6 6l12 12" />
            </svg>
          </button>
        </div>
      </div>

    </>,
    document.body,
  );
}
