import type { CSSProperties } from 'react';
import { useTranslation } from 'react-i18next';
import type { JunoCard as Card, JunoView } from '@veyvox/shared/src/juno';
import { Avatar } from '../ui/Avatar';
import { useFormatters } from '../../i18n/formatters';
import { uploadUrl } from '../../utils/assetUrls';
import { JunoCard } from './JunoCard';
import { JUNO_ASSETS } from './junoAssets';

type SeatedPlayer = JunoView['players'][number];

interface Props {
  card: Card;
  targets: readonly SeatedPlayer[];
  myNextCount: number;
  disabled: boolean;
  playerName: (person: SeatedPlayer) => string;
  teamOf: (userId: string) => 1 | 2 | undefined;
  onSelect: (targetUserId: string) => void;
  onCancel: () => void;
  onHoverTarget: (targetUserId: string | null) => void;
}

/** Royal glass target picker for Monarca hand swap. Keyboard reachable and Escape-cancelable. */
export function JunoMonarchPicker({
  card,
  targets,
  myNextCount,
  disabled,
  playerName,
  teamOf,
  onSelect,
  onCancel,
  onHoverTarget,
}: Props) {
  const { t } = useTranslation(['voice', 'common']);
  const { formatNumber } = useFormatters();
  return (
    <div
      className="juno-monarch-backdrop"
      onClick={event => {
        if (event.target === event.currentTarget) onCancel();
      }}
    >
      <fieldset
        className="juno-monarch-picker glass"
        onKeyDown={event => {
          if (event.key === 'Escape') {
            event.stopPropagation();
            event.preventDefault();
            onCancel();
          }
        }}
      >
        <legend className="sr-only">{t('juno.monarch.chooseTarget')}</legend>
        <div className="juno-monarch-picker-header">
          <div className="juno-monarch-picker-card" aria-hidden="true">
            <JunoCard card={card} />
          </div>
          <div className="juno-monarch-picker-copy">
            <div className="juno-monarch-picker-title">
              <img className="juno-monarch-crown" src={JUNO_ASSETS.crown} alt="" aria-hidden="true" draggable={false} />
              <h3>{t('juno.monarch.chooseTarget')}</h3>
            </div>
            <p>{t('juno.monarch.chooseSubtitle')}</p>
          </div>
        </div>
        <div className="juno-monarch-targets">
          {targets.map((person, index) => {
            const name = playerName(person);
            const team = teamOf(person.userId);
            const user = person.user?.id === person.userId ? person.user : undefined;
            const fanCount = Math.min(5, Math.max(1, person.cardCount));
            return (
              <button
                key={person.userId}
                type="button"
                autoFocus={index === 0}
                disabled={disabled}
                className="juno-monarch-target"
                aria-label={t('juno.monarch.swapWith', { name })}
                onMouseEnter={() => onHoverTarget(person.userId)}
                onMouseLeave={() => onHoverTarget(null)}
                onFocus={() => onHoverTarget(person.userId)}
                onBlur={() => onHoverTarget(null)}
                onClick={() => onSelect(person.userId)}
              >
                <span className="juno-monarch-target-avatar">
                  <span className="juno-avatar-frame">
                    {person.computer ? (
                      <span className="juno-computer-icon" aria-hidden="true">
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7">
                          <rect x="5" y="6" width="14" height="14" rx="4" />
                          <path d="M12 2v4M2 11h3m14 0h3M9 16h6" />
                          <circle cx="9" cy="11" r="1" />
                          <circle cx="15" cy="11" r="1" />
                        </svg>
                      </span>
                    ) : (
                      <Avatar
                        src={user && !user.isDeleted ? uploadUrl(user.avatar) : null}
                        name={name}
                        user={user}
                        userId={person.userId}
                        size={36}
                      />
                    )}
                    <img src={JUNO_ASSETS.avatarFrame} alt="" aria-hidden="true" draggable={false} />
                  </span>
                </span>
                <span className="juno-monarch-target-info">
                  <strong title={name}>{name}</strong>
                  <span className="juno-monarch-target-meta">
                    {team && (
                      <span className={`juno-team juno-team-${team === 1 ? 'a' : 'b'}`}>
                        {team === 1 ? t('juno.teamA') : t('juno.teamB')}
                      </span>
                    )}
                    <span className="juno-monarch-target-count">
                      {t('juno.cardCount', { count: person.cardCount })}
                    </span>
                  </span>
                </span>
                <span className="juno-monarch-target-fan" aria-hidden="true">
                  {Array.from({ length: fanCount }, (_, i) => (
                    <span
                      key={i}
                      className="juno-monarch-fan-card"
                      style={{ '--fan-offset': `${(i - (fanCount - 1) / 2) * 10}deg` } as CSSProperties}
                    >
                      <JunoCard back />
                    </span>
                  ))}
                </span>
                <span className="juno-monarch-swap-pill" aria-hidden="true">
                  <span>{formatNumber(myNextCount)}</span>
                  <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2.2">
                    <path d="M7 16 3 12l4-4M17 8l4 4-4 4M3 12h18" />
                  </svg>
                  <span>{formatNumber(person.cardCount)}</span>
                </span>
              </button>
            );
          })}
        </div>
        <div className="juno-monarch-picker-actions">
          <button type="button" className="juno-text-button" onClick={onCancel}>
            {t('common:actions.cancel')}
          </button>
        </div>
      </fieldset>
    </div>
  );
}
