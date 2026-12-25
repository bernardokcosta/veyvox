import React, { useEffect, useMemo, useRef, useState, useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { useUIStore } from '../../stores/uiStore';
import { goBackMobile } from '../../utils/mobileHistory';
import { useVoiceStore } from '../../stores/voiceStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useGameStore } from '../../stores/gameStore';
import { useCameraSwitch } from '../../hooks/useCameraSwitch';
import { useActiveDmCall } from '../../hooks/useActiveDmCall';
import {
  handleCameraAction,
  handleDisconnectAction,
  handleScreenShareAction,
  toggleDeafenFromControl,
  toggleMuteFromControl,
} from '../../utils/voiceActions';
import { VoiceGrid } from '../voice/VoiceGrid';
import { ConnectionInfoPopover } from '../voice/ConnectionInfoPopover';
import { SoundboardButton } from '../voice/SoundboardButton';
import { GamesButton } from '../games/GamesButton';
import { useGamePresentationStore } from '../games/gamePresentation';
import { deriveGridTiles } from '../../hooks/useLiveKit';
import { CameraSwitchIcon } from '../voice/CameraSwitchIcon';
import { VideoOnlyToggle } from '../voice/VideoOnlyToggle';
import { requestMicPermission } from '../../utils/voice';
import { isAfkVoiceChannel } from '../../utils/afkMove';
import { countWork } from '../../utils/gamePerf';

/** Seven of these share one row, also on a 320 px wide phone. */
const CONTROL = 'min-w-0 flex-1 max-w-[44px] h-11 rounded-full flex items-center justify-center transition-colors';

/**
 * Full-screen mobile voice/video call view.
 *
 * Renders the same `VoiceGrid` as desktop so cameras and screen-share tracks
 * subscribe + attach via the canonical `Track.attach()` pipeline. The grid
 * supports tap-to-focus (single tile takes the bulk of the viewport, others
 * collapse into a bottom strip) — feature parity with desktop's focused mode.
 *
 * Auto-focus on screen-share: when the user is not already focused on a
 * specific tile, the first available screen-share tile is auto-focused so
 * mobile users don't need to discover the tap-to-focus affordance to watch a
 * stream. Auto-focus is mobile-only behaviour; desktop preserves its
 * "render-everything-then-let-the-user-pick" pattern.
 */
export function MobileVoiceFullScreen() {
  countWork('render MobileVoiceFullScreen');
  const { t } = useTranslation(['voice', 'common']);
  const isTopScreen = useUIStore((s) => s.mobileStack.at(-1)?.screen === 'voice-full');
  const pushMobileScreen = useUIStore((s) => s.pushMobileScreen);
  const videoFilterRef = useRef<HTMLButtonElement>(null);
  const connectionInfoRef = useRef<HTMLButtonElement>(null);
  const [showConnectionInfo, setShowConnectionInfo] = useState(false);
  const closeConnectionInfo = useCallback(() => setShowConnectionInfo(false), []);

  const currentVoiceChannelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const selfMuted = useVoiceStore((s) => s.isMuted);
  const isDeafened = useVoiceStore((s) => s.isDeafened);
  const isCameraOn = useVoiceStore((s) => s.isCameraOn);
  const isScreenSharing = useVoiceStore((s) => s.isScreenSharing);
  const activeDmCall = useVoiceStore((s) => s.activeDmCall);
  const participants = useVoiceStore((s) => s.participants);
  const focusedParticipantId = useVoiceStore((s) => s.focusedParticipantId);
  const setFocusedParticipant = useVoiceStore((s) => s.setFocusedParticipant);

  const channels = useSpaceStore((s) => s.channels);
  const spaces = useSpaceStore((s) => s.spaces);
  const afk = isAfkVoiceChannel(spaces, currentVoiceChannelId);
  const isMuted = selfMuted || afk;
  const channelToSpaceMap = useSpaceStore((s) => s.channelToSpaceMap);

  const { title: dmCallTitle } = useActiveDmCall();

  const micPermissionDenied = useVoiceStore((s) => s.micPermissionDenied);

  const canReturnToFullscreenGame = useGamePresentationStore((s) => s.suspended && s.requested?.immersive === true);

  const { canSwitch, switchCamera } = useCameraSwitch(isCameraOn);

  // Track whether the user has explicitly chosen focus (manual tap) vs.
  // auto-focus we set on screen-share publish. Once the user manually
  // focuses or unfocuses anything during this screen's lifetime, we stop
  // auto-focusing.
  const userTouchedFocusRef = useRef(false);
  const lastAutoFocusedKeyRef = useRef<string | null>(null);

  // Pre-compute tiles for screen-share auto-focus detection. Cheap (same
  // derivation VoiceGrid runs).
  const tiles = useMemo(() => deriveGridTiles(participants), [participants]);

  // Auto-focus screen-share on mobile.
  // - Trigger only when the user has not manually changed focus during this
  //   screen lifetime AND the current focus is either null or a stale tile
  //   that no longer exists.
  // - Picks the first live screen-share tile of someone else. The phone's own
  //   share would show this very screen, inside itself without end.
  useEffect(() => {
    if (userTouchedFocusRef.current) return;
    const gameState = useGameStore.getState();
    if (gameState.joinedRoom && gameState.focused) return;

    const liveStreamTiles = tiles.filter(
      (t) => t.kind === 'stream' && !t.participant.isLocal && t.screenTrack?.readyState === 'live',
    );
    if (liveStreamTiles.length === 0) return;

    const firstStreamKey = liveStreamTiles[0]?.key;
    if (!firstStreamKey) return;

    // Already focused on this stream — nothing to do.
    if (focusedParticipantId === firstStreamKey) {
      lastAutoFocusedKeyRef.current = firstStreamKey;
      return;
    }

    // Don't override an existing manual focus on a still-valid tile. The
    // VoiceGrid effect already clears focus when the focused tile vanishes,
    // so reaching here with a non-null focusedParticipantId means the user
    // is intentionally focused on something else (cleared by us only if it
    // matches the previous auto-focus).
    if (
      focusedParticipantId &&
      focusedParticipantId !== lastAutoFocusedKeyRef.current
    ) {
      return;
    }

    setFocusedParticipant(firstStreamKey);
    lastAutoFocusedKeyRef.current = firstStreamKey;
  }, [tiles, focusedParticipantId, setFocusedParticipant]);

  // Wrap setFocusedParticipant so we can flag user-initiated focus changes.
  // Replace the store action *transparently* via a subscription is fragile;
  // instead we wrap by intercepting through a custom click layer below. The
  // VoiceGrid uses the store's setFocusedParticipant directly for clicks —
  // we can't override that without forking VoiceGrid. Workaround: mark the
  // flag whenever focusedParticipantId changes to a value other than what
  // we auto-focused.
  useEffect(() => {
    if (focusedParticipantId === null) {
      // User dismissed focus (or VoiceGrid cleared it on stale). Either way,
      // the user has now interacted; do not re-auto-focus the same stream.
      if (lastAutoFocusedKeyRef.current !== null) {
        userTouchedFocusRef.current = true;
      }
    } else if (focusedParticipantId !== lastAutoFocusedKeyRef.current) {
      // User picked a different tile — manual interaction.
      userTouchedFocusRef.current = true;
    }
  }, [focusedParticipantId]);

  // Reset focus state when leaving the screen / call.
  useEffect(() => {
    return () => {
      // On unmount, clear focus so re-entering is a clean slate.
      useVoiceStore.getState().setFocusedParticipant(null);
    };
  }, []);

  // The call ended, here or elsewhere: leave its screen.
  const inCall = Boolean(currentVoiceChannelId || activeDmCall);
  useEffect(() => {
    if (!inCall && isTopScreen) goBackMobile();
  }, [inCall, isTopScreen]);

  if (!inCall) return null;

  // A DM call has no voice channel (the two are exclusive).
  const isDmCall = !currentVoiceChannelId;
  let channelName = t('voice:status.voiceCall');
  let spaceName = '';

  if (isDmCall) {
    channelName = dmCallTitle ?? t('voice:status.dmCall');
  } else {
    const ch = channels.find((c) => c.id === currentVoiceChannelId);
    if (ch) {
      channelName = ch.name;
      const spaceId = channelToSpaceMap.get(ch.id);
      const space = spaceId ? spaces.find((s) => s.id === spaceId) : null;
      if (space) spaceName = space.name;
    }
  }

  const handleDisconnect = () => {
    handleDisconnectAction();
    goBackMobile();
  };

  return (
    <div className="theme-dark flex flex-col h-full bg-surface-base">
      {/* Header */}
      <header className="h-12 flex items-center gap-2 px-3 border-b border-border-soft shrink-0">
        <button
          onClick={goBackMobile}
          className="w-8 h-8 touch:w-10 touch:h-10 flex items-center justify-center text-txt-secondary hover:text-txt-primary"
          aria-label={t('voice:mobileCall.collapse')}
        >
          <svg
            className="w-5 h-5"
            fill="none"
            viewBox="0 0 24 24"
            stroke="currentColor"
            strokeWidth={2}
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              d="M19.5 8.25l-7.5 7.5-7.5-7.5"
            />
          </svg>
        </button>
        <div className="flex-1 min-w-0">
          <h1 className="text-sm font-semibold text-txt-primary truncate">
            {channelName}
          </h1>
          {spaceName && (
            <p className="text-[11px] text-txt-tertiary truncate">{spaceName}</p>
          )}
        </div>
        <span className="text-xs text-txt-tertiary">
          {t('voice:mobileCall.connectedCount', { count: participants.length })}
        </span>
        {canReturnToFullscreenGame && (
          <button
            type="button"
            onClick={() => useGamePresentationStore.getState().suspend(false)}
            className="w-8 h-8 touch:w-10 touch:h-10 shrink-0 flex items-center justify-center text-txt-secondary hover:text-txt-primary"
            aria-label={t('voice:games.fullscreen')}
          >
            <svg className="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" strokeWidth={1.75} strokeLinecap="round" strokeLinejoin="round">
              <path d="M3.75 3.75v4.5m0-4.5h4.5m-4.5 0L9 9M3.75 20.25v-4.5m0 4.5h4.5m-4.5 0L9 15M20.25 3.75h-4.5m4.5 0v4.5m0-4.5L15 9m5.25 11.25h-4.5m4.5 0v-4.5m0 4.5L15 15" />
            </svg>
          </button>
        )}
        <button
          ref={connectionInfoRef}
          type="button"
          onClick={() => setShowConnectionInfo((open) => !open)}
          className="w-8 h-8 touch:w-10 touch:h-10 shrink-0 flex items-center justify-center text-txt-secondary hover:text-txt-primary"
          aria-label={t('voice:controls.connectionInfo')}
          aria-expanded={showConnectionInfo}
        >
          <svg className="w-5 h-5" viewBox="0 0 24 24" fill="currentColor">
            <path d="M1 9l2 2c4.97-4.97 13.03-4.97 18 0l2-2C16.93 2.93 7.08 2.93 1 9zm8 8l3 3 3-3c-1.65-1.66-4.34-1.66-6 0zm-4-4l2 2c2.76-2.76 7.24-2.76 10 0l2-2C15.14 9.14 8.87 9.14 5 13z" />
          </svg>
        </button>
        <ConnectionInfoPopover open={showConnectionInfo} onClose={closeConnectionInfo} anchorRef={connectionInfoRef} />
        <VideoOnlyToggle ref={videoFilterRef} className="w-10 h-10 shrink-0 rounded-lg flex items-center justify-center" />
        {!isDmCall && (
          <button
            onClick={() => pushMobileScreen('members')}
            className="w-8 h-8 touch:w-10 touch:h-10 flex items-center justify-center text-txt-secondary hover:text-txt-primary"
            aria-label={t('voice:mobileCall.viewMembers')}
          >
            <svg
              className="w-5 h-5"
              fill="none"
              viewBox="0 0 24 24"
              stroke="currentColor"
              strokeWidth={1.5}
            >
              <path
                strokeLinecap="round"
                strokeLinejoin="round"
                d="M15 19.128a9.38 9.38 0 002.625.372 9.337 9.337 0 004.121-.952 4.125 4.125 0 00-7.533-2.493M15 19.128v-.003c0-1.113-.285-2.16-.786-3.07M15 19.128v.106A12.318 12.318 0 018.624 21c-2.331 0-4.512-.645-6.374-1.766l-.001-.109a6.375 6.375 0 0111.964-3.07M12 6.375a3.375 3.375 0 11-6.75 0 3.375 3.375 0 016.75 0zm8.25 2.25a2.625 2.625 0 11-5.25 0 2.625 2.625 0 015.25 0z"
              />
            </svg>
          </button>
        )}
      </header>

      {/* Mic-permission denial banner. Surfaces only when the user joined
          voice without granting microphone access (most common on iOS PWA
          where the permission prompt missed its user-gesture window, and
          the user denied or dismissed). The retry button is the second
          user-gesture entry-point — it calls `getUserMedia` synchronously
          inside the click handler so iOS surfaces the prompt cleanly. On
          success the flag clears and `useLiveKit syncMic` re-fires to
          publish the freshly acquired mic track. */}
      {micPermissionDenied && (
        <div className="mx-2 mt-2 px-3 py-2.5 rounded-lg bg-accent-amber/10 border border-accent-amber/30 flex items-center gap-3 shrink-0">
          <svg
            className="w-5 h-5 text-accent-amber shrink-0"
            fill="none"
            viewBox="0 0 24 24"
            stroke="currentColor"
            strokeWidth={1.75}
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M3 3l18 18"
            />
          </svg>
          <div className="flex-1 min-w-0">
            <p className="text-[12px] font-medium text-accent-amber">
              {t('voice:mobileCall.micDenied.title')}
            </p>
            <p className="text-[11px] text-txt-tertiary leading-tight mt-0.5">
              {t('voice:mobileCall.micDenied.description')}
            </p>
          </div>
          <button
            type="button"
            onClick={() => {
              void requestMicPermission();
            }}
            className="text-[11px] font-medium px-3 py-1.5 touch:min-h-10 rounded-md bg-accent-amber/20 text-accent-amber hover:bg-accent-amber/30 transition-colors shrink-0"
          >
            {t('voice:mobileCall.micDenied.allow')}
          </button>
        </div>
      )}

      {/* Participant grid — VoiceGrid handles attach/detach, tap-to-focus,
          screen-share tiles, mute overlays, context menus. Identical
          rendering pipeline to desktop. */}
      <div className="flex-1 flex flex-col min-h-0 overflow-hidden">
        <VoiceGrid participants={participants} videoFilterRef={videoFilterRef} />
      </div>

      {/* Above the bar, or beside it on a phone held sideways: floating over
          the grid the switch hid names and badges. */}
      <div className="shrink-0 flex flex-col items-center landscape:flex-row landscape:justify-center landscape:px-2">
      {isCameraOn && canSwitch && (
          <button
            type="button"
            onClick={switchCamera}
            className="min-h-[44px] shrink-0 mb-2 landscape:mr-2 px-5 rounded-full bg-surface-elevated text-txt-primary text-sm font-medium flex items-center gap-2 active:scale-95 transition-transform"
          >
            <CameraSwitchIcon />
            <span>{t('voice:camera.switch')}</span>
          </button>
      )}

      {/* Control bar */}
      <div
        className="glass-bubble w-[calc(100%_-_1rem)] landscape:w-full landscape:max-w-lg landscape:min-w-0 rounded-2xl px-2 py-2.5"
        style={{ marginBottom: 'calc(0.5rem + var(--safe-bottom))' }}
      >
        <div className="mx-auto max-w-md flex items-center justify-around gap-1">
        {/* Mute */}
        <button
           onClick={toggleMuteFromControl}
           disabled={afk}
          className={`${CONTROL} ${
            isMuted
              ? 'bg-accent-rose/20 text-accent-rose'
              : 'bg-surface-elevated text-txt-primary hover:bg-interactive-hover'
          }`}
           aria-label={afk ? t('voice:badges.mutedNoPermission') : t(isMuted ? 'voice:controls.unmute' : 'voice:controls.mute')}
        >
          <svg
            className="w-5 h-5"
            fill="none"
            viewBox="0 0 24 24"
            stroke="currentColor"
            strokeWidth={1.5}
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z"
            />
            {isMuted && (
              <path
                strokeLinecap="round"
                strokeLinejoin="round"
                d="M3 3l18 18"
              />
            )}
          </svg>
        </button>

        {/* Deafen */}
        <button
          onClick={toggleDeafenFromControl}
          className={`${CONTROL} ${
            isDeafened
              ? 'bg-accent-rose/20 text-accent-rose'
              : 'bg-surface-elevated text-txt-primary hover:bg-interactive-hover'
          }`}
          aria-label={isDeafened ? t('voice:controls.undeafen') : t('voice:controls.deafen')}
        >
          <svg
            className="w-5 h-5"
            fill="none"
            viewBox="0 0 24 24"
            stroke="currentColor"
            strokeWidth={1.5}
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              d="M19.114 5.636a9 9 0 010 12.728M16.463 8.288a5.25 5.25 0 010 7.424M6.75 8.25l4.72-4.72a.75.75 0 011.28.53v15.88a.75.75 0 01-1.28.53l-4.72-4.72H4.51c-.88 0-1.704-.507-1.938-1.354A9.01 9.01 0 012.25 12c0-.83.112-1.633.322-2.396C2.806 8.756 3.63 8.25 4.51 8.25H6.75z"
            />
            {isDeafened && (
              <path
                strokeLinecap="round"
                strokeLinejoin="round"
                d="M3 3l18 18"
              />
            )}
          </svg>
        </button>

        {/* Camera */}
        <button
            onClick={handleCameraAction}
            className={`${CONTROL} ${
              isCameraOn
                ? 'bg-accent-mint/20 text-accent-mint'
                : 'bg-surface-elevated text-txt-primary hover:bg-interactive-hover'
            }`}
            aria-label={isCameraOn ? t('voice:camera.turnOff') : t('voice:camera.turnOn')}
          >
            <svg
              className="w-5 h-5"
              fill="none"
              viewBox="0 0 24 24"
              stroke="currentColor"
              strokeWidth={1.5}
            >
              <path
                strokeLinecap="round"
                d="M15.75 10.5l4.72-4.72a.75.75 0 011.28.53v11.38a.75.75 0 01-1.28.53l-4.72-4.72M4.5 18.75h9.75a2.25 2.25 0 002.25-2.25V7.5a2.25 2.25 0 00-2.25-2.25H4.5A2.25 2.25 0 002.25 7.5v9A2.25 2.25 0 004.5 18.75z"
              />
            </svg>
          </button>

        {/* Screen share — uses canonical handleScreenShareAction so the
            getDisplayMedia call actually fires (and propagates errors via
            voiceActions). The previous voiceStore.toggleScreenShare flipped
            only the boolean and never started capture. */}
        <button
          onClick={handleScreenShareAction}
          className={`${CONTROL} ${
            isScreenSharing
              ? 'bg-accent-mint/20 text-accent-mint'
              : 'bg-surface-elevated text-txt-primary hover:bg-interactive-hover'
          }`}
          aria-label={
            isScreenSharing ? t('voice:mobileCall.stopSharingScreen') : t('voice:mobileCall.shareScreen')
          }
        >
          <svg
            className="w-5 h-5"
            fill="none"
            viewBox="0 0 24 24"
            stroke="currentColor"
            strokeWidth={1.5}
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              d="M9 17.25v1.007a3 3 0 01-.879 2.122L7.5 21h9l-.621-.621A3 3 0 0115 18.257V17.25m6-12V15a2.25 2.25 0 01-2.25 2.25H5.25A2.25 2.25 0 013 15V5.25m18 0A2.25 2.25 0 0018.75 3H5.25A2.25 2.25 0 003 5.25m18 0V12a9 9 0 01-9 9m0 0a9 9 0 01-9-9"
            />
          </svg>
        </button>

        <SoundboardButton className={`${CONTROL} bg-surface-elevated text-txt-primary`} />
        <GamesButton className={`${CONTROL} bg-surface-elevated text-txt-primary`} />
        {/* Disconnect */}
        <button
          onClick={handleDisconnect}
          className={`${CONTROL} bg-accent-rose text-white hover:bg-accent-rose/80`}
          aria-label={t('voice:mobileCall.disconnect')}
        >
          <svg
            className="w-5 h-5"
            fill="none"
            viewBox="0 0 24 24"
            stroke="currentColor"
            strokeWidth={2}
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              d="M15.75 9V5.25A2.25 2.25 0 0013.5 3h-6a2.25 2.25 0 00-2.25 2.25v13.5A2.25 2.25 0 007.5 21h6a2.25 2.25 0 002.25-2.25V15m3 0l3-3m0 0l-3-3m3 3H9"
            />
          </svg>
        </button>
        </div>
      </div>
      </div>
    </div>
  );
}
