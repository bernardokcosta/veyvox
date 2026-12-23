import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { isAndroidScreenShareReady, isAndroidWebView, subscribeAndroidScreenShare } from '../../platform/androidScreenShare';
import { useBackLayer } from '../../hooks/useBackLayer';
import { useDragToClose } from '../../hooks/useDragToClose';
import { getActiveRoom } from '../../hooks/useLiveKit';
import { usePortalContainer } from '../../hooks/usePortalContainer';
import { useScreenShareSetupStore } from '../../stores/screenShareSetupStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { isCaptureCancellation, isScreenCaptureSupported, publishScreenShare, stageScreenCapture } from '../../utils/screenShare';
import { broadcastVoiceStatus } from '../../utils/voice';
import { StreamQualityControls } from './StreamQualityControls';

/**
 * Starting a screen share on a phone: a bottom sheet with one button.
 *
 * There is nothing to pick here. Android (or the browser) asks what to share
 * in its own dialog, and that answer is the confirmation, so the share is live
 * as soon as it is given. No preview either: on a phone it would only film
 * itself. Closing the sheet abandons a capture still being asked for.
 */
export function ScreenShareSheet() {
  const isOpen = useScreenShareSetupStore((s) => s.isOpen);
  return isOpen ? <OpenScreenShareSheet /> : null;
}

type Problem = 'captureFailed' | 'startFailed';

function OpenScreenShareSheet() {
  const { t } = useTranslation(['voice', 'common']);
  const close = useScreenShareSetupStore((s) => s.close);
  const isScreenSharing = useVoiceStore((s) => s.isScreenSharing);
  const portalContainer = usePortalContainer();
  // The Android shell may offer its capture only after the sheet opened.
  useSyncExternalStore(subscribeAndroidScreenShare, isAndroidScreenShareReady);
  const [starting, setStarting] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const attempt = useRef<AbortController | null>(null);

  useBackLayer(true, close);
  const { sheetStyle, handleProps, hasInteracted } = useDragToClose({ onClose: close });

  useEffect(() => () => attempt.current?.abort(), []);

  // Started some other way meanwhile: this sheet no longer applies.
  useEffect(() => {
    if (isScreenSharing && !starting) close();
  }, [isScreenSharing, starting, close]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') close(); };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [close]);

  const start = useCallback(async () => {
    const abort = new AbortController();
    attempt.current = abort;
    setProblem(null);
    setStarting(true);
    try {
      const stream = await stageScreenCapture({ signal: abort.signal });
      const room = getActiveRoom();
      if (abort.signal.aborted) return;
      // Published or stopped by publishScreenShare from here on.
      if (room && await publishScreenShare(room, stream)) {
        broadcastVoiceStatus();
        attempt.current = null;
        if (!abort.signal.aborted) close();
        return;
      }
      if (!room) stream.getTracks().forEach((track) => track.stop());
      if (!abort.signal.aborted) setProblem('startFailed');
    } catch (error) {
      if (abort.signal.aborted) return;
      // Declining the system's question is an answer, not a fault.
      if (!isCaptureCancellation(error)) {
        console.error('[ScreenShareSheet] Capture failed:', error);
        setProblem('captureFailed');
      }
    } finally {
      if (!abort.signal.aborted) setStarting(false);
    }
  }, [close]);

  const android = isAndroidWebView();
  const supported = isScreenCaptureSupported();

  return createPortal(
    <>
      <div className="fixed inset-0 z-[200] bg-black/50 animate-fade-in" onClick={close} />
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t('voice:screenPicker.title')}
        data-testid="screen-share-sheet"
        className={`fixed inset-x-0 bottom-0 z-[201] mx-auto w-full max-w-lg rounded-t-2xl glass-modal flex flex-col ${
          hasInteracted ? '' : 'animate-slide-up-sheet'
        }`}
        style={{ paddingBottom: 'var(--safe-bottom)', maxHeight: 'calc(88*var(--app-dvh))', ...sheetStyle }}
      >
        <div {...handleProps} className="shrink-0 touch-none px-5">
          <div className="w-10 h-1 rounded-full bg-white/20 mx-auto mt-3 mb-4" />
          <div className="flex items-center gap-3.5 pb-1">
            <span className="w-11 h-11 shrink-0 rounded-full bg-accent-primary/20 text-accent-primary flex items-center justify-center">
              <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.75} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <rect x="6.5" y="2.5" width="11" height="19" rx="2.5" />
                <path d="M12 15.5v-6m-2.5 2.5L12 9.5l2.5 2.5" />
              </svg>
            </span>
            <h2 className="min-w-0 text-lg font-bold leading-tight text-txt-primary">{t('voice:screenPicker.title')}</h2>
          </div>
        </div>

        <div className="min-h-0 overflow-y-auto px-5 pt-2 pb-4">
          {supported ? (
            <>
              <p className="text-sm leading-relaxed text-txt-secondary">
                {android ? t('voice:screenPicker.phoneHint') : t('voice:screenPicker.chooseHint')}
              </p>
              <button
                type="button"
                onClick={() => setSettingsOpen((open) => !open)}
                aria-expanded={settingsOpen}
                className="mt-4 w-full min-h-[48px] px-4 rounded-xl bg-white/[0.05] flex items-center justify-between gap-3 text-left text-sm font-medium text-txt-primary"
              >
                {t('voice:streamSettings.title')}
                <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={2} strokeLinecap="round" strokeLinejoin="round"
                  className={`shrink-0 text-txt-tertiary transition-transform ${settingsOpen ? 'rotate-180' : ''}`} aria-hidden="true">
                  <path d="M6 9l6 6 6-6" />
                </svg>
              </button>
              {settingsOpen && (
                <div className="mt-2 rounded-xl bg-white/[0.03] p-4">
                  <StreamQualityControls capturePending={starting} />
                </div>
              )}
            </>
          ) : (
            <p className="text-sm leading-relaxed text-txt-danger" role="alert">
              {android ? t('voice:screenPicker.unsupportedAndroid') : t('voice:screenPicker.unsupported')}
            </p>
          )}
          {problem && (
            <p className="mt-3 text-sm text-txt-danger" role="alert">{t(`voice:screenPicker.${problem}`)}</p>
          )}
        </div>

        <div className="shrink-0 flex flex-col px-5 pb-4 pt-1">
          {supported && (
            <button
              type="button"
              onClick={() => { void start(); }}
              disabled={starting}
              aria-busy={starting}
              className="min-h-[52px] px-4 mb-2 rounded-full bg-accent-primary text-white text-base font-semibold transition-opacity disabled:opacity-60"
            >
              {starting ? t('common:states.loading') : t('voice:screenPicker.start')}
            </button>
          )}
          <button
            type="button"
            onClick={close}
            className="min-h-[44px] px-4 rounded-full text-sm font-medium text-txt-secondary"
          >
            {t('common:actions.cancel')}
          </button>
        </div>
      </div>
    </>,
    portalContainer,
  );
}
