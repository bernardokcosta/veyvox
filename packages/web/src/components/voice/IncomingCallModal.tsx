import React, { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useVoiceStore } from '../../stores/voiceStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { isGameOnScreen, useGameStore } from '../../stores/gameStore';
import { userDisplayName } from '../../utils/identity';
import { declineIncomingDmCall } from '../../utils/dmCall';
import { acceptIncomingDmCall } from '../../utils/voiceActions';
import { useCanonicalUserView } from '../../utils/userViewLookup';
import { Avatar } from '../ui/Avatar';
import type { User } from '@veyvox/shared';

/** How long the server rings a call before it ends it as missed (`createDmRoom` in ws/handler.ts). */
const RING_MS = 60_000;

export function IncomingCallModal() {
  const { t } = useTranslation(['voice', 'common']);
  const incomingCall = useVoiceStore((s) => s.incomingCall);
  const acceptBlocked = useVoiceStore((s) => !!s.incomingCall && s.pendingDmCancels.has(s.incomingCall.dmChannelId));
  // Somebody playing is not interrupted: a small still card in the corner, the game free beside it.
  const besideGame = useGameStore(isGameOnScreen);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Not answering is not declining: a reject here would end the call for the
  // caller and for this account's other devices, and record it as rejected.
  // The server ends the ring itself; this only clears a card its event did not
  // reach (the socket is down, or a group call others already answered).
  useEffect(() => {
    if (incomingCall) {
      timerRef.current = setTimeout(() => useVoiceStore.getState().setIncomingCall(null), RING_MS);
    }
    return () => {
      if (timerRef.current) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };
  }, [incomingCall]);

  const dmChannels = useSpaceStore((s) => s.dmChannels);

  const _FALLBACK_USER = { id: '', username: '', createdAt: 0, isAdmin: false } as User;
  // Look up caller member before the early return so useCanonicalUserView is always called
  const _rawCallerMember = (() => {
    if (!incomingCall) return null;
    const dmChannel = dmChannels.find(d => d.id === incomingCall.dmChannelId);
    return dmChannel?.members.find(m => m.id === incomingCall.callerId) ?? null;
  })();
  const _canonicalCaller = useCanonicalUserView(_rawCallerMember ?? _FALLBACK_USER);
  const callerMember = _rawCallerMember ? _canonicalCaller : null;

  if (!incomingCall) return null;

  const callerAvatarId = incomingCall.callerId;
  const callerBaseName = callerMember ? userDisplayName(callerMember) : incomingCall.callerName;

  const handleDecline = () => {
    if (timerRef.current) clearTimeout(timerRef.current);
    declineIncomingDmCall();
  };

  return (
    <div
      data-testid="incoming-call"
      className={besideGame
        ? 'fixed z-[100] right-3 top-[calc(3.5rem+var(--safe-top))] max-w-[calc(100*var(--app-vw)-1.5rem)]'
        : 'fixed inset-0 z-[100] flex items-center justify-center'}
    >
      {/* Backdrop */}
      {!besideGame && <div className="absolute inset-0 bg-black/50" />}

      {/* Call card */}
      <div className={`relative glass-modal rounded-lg overflow-hidden ${besideGame ? '' : 'call-refraction w-[340px] animate-fade-in animate-slide-up'}`}>
        {/* Liquid ripple orbs — soft radial gradients with blur */}
        {!besideGame && <div className="absolute inset-0 overflow-hidden pointer-events-none">
          {[0, 1.3, 2.6].map((delay, i) => (
            <div
              key={i}
              className="absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2 w-[180px] h-[180px] rounded-full blur-xl animate-call-ripple"
              style={{
                animationDelay: `${delay}s`,
                background: 'radial-gradient(circle, rgba(134,239,172,0.18) 0%, rgba(134,239,172,0.06) 35%, rgba(134,239,172,0.02) 55%, transparent 70%)',
              }}
            />
          ))}
        </div>}

        {/* Content */}
        <div className={`relative z-[2] flex items-center ${besideGame ? 'p-3 gap-3' : 'p-8 flex-col gap-4'}`}>
          {/* Caller avatar */}
          <div className={`rounded-full shrink-0 ${besideGame ? '' : 'animate-call-glow'}`}>
            <Avatar
              src={callerMember?.avatar}
              avatarColor={callerMember?.avatarColor}
              userId={callerAvatarId}
              name={callerBaseName}
              size={besideGame ? 40 : 80}
            />
          </div>

          {/* Caller info */}
          <div className={besideGame ? 'min-w-0' : 'text-center'}>
            <h3 className={`font-bold text-txt-primary ${besideGame ? 'text-sm truncate' : 'text-[20px]'}`}>{callerBaseName}</h3>
            <p className={`text-txt-tertiary ${besideGame ? 'text-xs truncate' : 'text-[14px] mt-1'}`}>{t('voice:incomingCall.status')}</p>
          </div>

          {/* Action buttons */}
          <div className={`flex items-center shrink-0 ${besideGame ? 'gap-2' : 'gap-6 mt-2'}`}>
            {/* Decline */}
            <button
              onClick={handleDecline}
              className={`${besideGame ? 'w-10 h-10' : 'w-14 h-14 backdrop-blur-sm'} rounded-full bg-accent-rose/20 border border-accent-rose/30 flex items-center justify-center transition-all duration-200 hover:bg-accent-rose/35 group`}
              title={t('common:actions.decline')}
            >
              <svg width={besideGame ? 20 : 28} height={besideGame ? 20 : 28} viewBox="0 0 24 24" fill="currentColor" className="text-accent-rose group-hover:scale-110 transition-transform">
                <path d="M12 9c-1.6 0-3.15.25-4.6.72v3.1c0 .39-.23.74-.56.9-.98.49-1.87 1.12-2.66 1.85-.18.18-.43.28-.7.28-.28 0-.53-.11-.71-.29L.29 13.08c-.18-.17-.29-.42-.29-.7 0-.28.11-.53.29-.71C3.34 8.78 7.46 7 12 7s8.66 1.78 11.71 4.67c.18.18.29.43.29.71 0 .28-.11.53-.29.71l-2.48 2.48c-.18.18-.43.29-.71.29-.27 0-.52-.11-.7-.28-.79-.74-1.69-1.36-2.67-1.85-.33-.16-.56-.5-.56-.9v-3.1C15.15 9.25 13.6 9 12 9z" />
              </svg>
            </button>

            {/* Accept */}
            <button
              onClick={acceptIncomingDmCall}
              disabled={acceptBlocked}
              className={`${besideGame ? 'w-10 h-10' : 'w-14 h-14 backdrop-blur-sm enabled:animate-call-button-glow'} rounded-full bg-status-online/20 border border-status-online/30 flex items-center justify-center transition-all duration-200 enabled:hover:bg-status-online/35 disabled:opacity-50 group`}
              title={t('common:actions.accept')}
            >
              <svg width={besideGame ? 20 : 28} height={besideGame ? 20 : 28} viewBox="0 0 24 24" fill="currentColor" className="text-status-online group-hover:scale-110 transition-transform">
                <path d="M6.62 10.79c1.44 2.83 3.76 5.14 6.59 6.59l2.2-2.2c.27-.27.67-.36 1.02-.24 1.12.37 2.33.57 3.57.57.55 0 1 .45 1 1V20c0 .55-.45 1-1 1-9.39 0-17-7.61-17-17 0-.55.45-1 1-1h3.5c.55 0 1 .45 1 1 0 1.25.2 2.45.57 3.57.11.35.03.74-.25 1.02l-2.2 2.2z" />
              </svg>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
