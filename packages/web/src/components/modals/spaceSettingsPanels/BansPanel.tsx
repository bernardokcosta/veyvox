import React, { useState, useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useFormatters } from '../../../i18n/formatters';
import { describeError } from '../../../i18n/errors';
import { Avatar } from '../../ui/Avatar';
import { api } from '../../../api/client';
import { useAuthStore } from '../../../stores/authStore';

interface Ban {
  spaceId: string;
  userId: string;
  reason: string | null;
  bannedBy: string;
  createdAt: number;
  user: { id: string; username: string; displayName?: string | null; avatar?: string | null } | null;
  moderator: { id: string; username: string; displayName?: string | null } | null;
}

interface BansPanelProps {
  spaceId: string;
}

export function BansPanel({ spaceId }: BansPanelProps) {
  const revision = useAuthStore(s => s.sessionRevision);
  return <BansContent key={JSON.stringify([revision, spaceId])} spaceId={spaceId} revision={revision} />;
}

function BansContent({ spaceId, revision }: BansPanelProps & { revision: number }) {
  const { t } = useTranslation(['spaces', 'common']);
  const f = useFormatters();

  const [bans, setBans] = useState<Ban[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState('');

  const alive = useRef(true);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);
  const current = () => alive.current && revision === useAuthStore.getState().sessionRevision;

  useEffect(() => {
    let active = true;
    void api.spaces.getBans(spaceId).then(data => {
      if (active && revision === useAuthStore.getState().sessionRevision) setBans(data);
    }).catch(err => {
      if (active && revision === useAuthStore.getState().sessionRevision) setError(describeError(err));
    }).finally(() => { if (active && revision === useAuthStore.getState().sessionRevision) setIsLoading(false); });
    return () => { active = false; };
  }, [spaceId, revision]);

  const handleUnban = async (userId: string) => {
    if (!current()) return;
    try {
      await api.spaces.unban(spaceId, userId);
      if (current()) setBans((prev) => prev.filter((b) => b.userId !== userId));
    } catch (err) {
      if (current()) setError(describeError(err));
    }
  };

  if (isLoading) {
    return (
      <div className="flex items-center justify-center py-8">
        <div className="text-txt-tertiary text-sm">{t('spaces:bans.loading')}</div>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <h2 className="text-lg font-semibold text-txt-primary mb-6">{t('spaces:bans.title')}</h2>
      {error && (
        <div className="p-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-sm">{error}</div>
      )}

      <p className="text-xs text-txt-tertiary">{t('spaces:bans.description')}</p>

      {bans.length === 0 ? (
        <div className="text-center py-8 text-txt-tertiary text-sm">{t('spaces:bans.empty')}</div>
      ) : (
        <div>
          <div className="text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5">
            {t('spaces:bans.listHeading', { total: f.formatNumber(bans.length) })}
          </div>
          <div className="rounded-lg bg-tint/[0.02] p-2">
            <div className="space-y-0.5">
              {bans.map((ban) => {
                const displayName = ban.user?.displayName ?? ban.user?.username ?? ban.userId;
                const moderatorName = ban.moderator?.displayName ?? ban.moderator?.username ?? ban.bannedBy;
                const bannedDate = f.formatNumericDate(ban.createdAt);

                return (
                  <div key={ban.userId} className="flex items-center justify-between p-2 rounded hover:bg-interactive-hover transition-colors">
                    <div className="flex items-center gap-2 min-w-0">
                      <Avatar
                        src={ban.user?.avatar ?? null}
                        name={displayName}
                        size={32}
                        userId={ban.userId}
                      />
                      <div className="min-w-0">
                        <div className="text-sm font-medium truncate">{displayName}</div>
                        <div className="text-[11px] text-txt-tertiary truncate">
                          {ban.reason
                            ? t('spaces:bans.bannedByWithReason', { moderator: moderatorName, date: bannedDate, reason: ban.reason })
                            : t('spaces:bans.bannedBy', { moderator: moderatorName, date: bannedDate })}
                        </div>
                      </div>
                    </div>
                    <button
                      onClick={() => handleUnban(ban.userId)}
                      className="px-2 py-1 touch:min-h-10 text-xs text-txt-secondary hover:text-txt-primary hover:bg-surface-base rounded transition-colors flex-shrink-0"
                    >
                      {t('spaces:bans.unban')}
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
