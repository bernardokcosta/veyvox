import { useState, useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useFormatters } from '../../i18n/formatters';
import { describeError } from '../../i18n/errors';
import { Modal } from '../ui/Modal';
import { useUIStore } from '../../stores/uiStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useAuthStore } from '../../stores/authStore';
import { useJoinRequestStore } from '../../stores/joinRequestStore';
import { api } from '../../api/client';
import { uploadUrl } from '../../utils/assetUrls';
import { Avatar } from '../ui/Avatar';
import { hasPermissionBit, PermissionBits } from '../../utils/permissions';
import { OverviewPanel, MembersPanel, RolesPanel, BansPanel, SoundboardPanel, AfkPanel, StickerPackPanel, SpaceGamesPanel, SettingsPanelSuspense } from './lazySettingsPanels';
import { useVisibilityOptions } from './spaceSettingsPanels/spaceOptions';
import type { SpaceVisibility, JoinRequest } from '@veyvox/shared';

const DESCRIPTION_MAX_LENGTH = 200;

/** Core invitation access and metadata; independent of any discovery settings. */
export function AccessPanel({ spaceId }: { spaceId: string }) {
  const revision = useAuthStore(s => s.sessionRevision);
  return <AccessContent key={JSON.stringify([revision, spaceId])} spaceId={spaceId} revision={revision} />;
}

function AccessContent({ spaceId, revision }: { spaceId: string; revision: number }) {
  const { t } = useTranslation(['spaces', 'common']);
  const visibilityOptions = useVisibilityOptions();
  const space = useSpaceStore(s => s.spaces.find(space => space.id === spaceId));
  const updateSpace = useSpaceStore(s => s.updateSpace);
  const addToast = useUIStore(s => s.addToast);
  const [visibility, setVisibility] = useState<SpaceVisibility>(space?.visibility ?? 'private');
  const [description, setDescription] = useState(space?.description ?? '');
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState('');
  const alive = useRef(true);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);
  const current = () => alive.current && revision === useAuthStore.getState().sessionRevision;

  useEffect(() => {
    setVisibility(space?.visibility ?? 'private');
    setDescription(space?.description ?? '');
    setSaveError('');
    // Overview saves replace the space object too. Only access-field or
    // identity changes should reseed this independent draft.
  }, [spaceId, space?.visibility, space?.description]);
  if (!space) return null;

  const hasChanges = visibility !== space.visibility || description !== (space.description ?? '');
  const handleSave = async () => {
    setSaving(true); setSaveError('');
    try {
      await updateSpace(spaceId, { visibility, description: description.trim() });
      if (!current()) return;
      addToast(t('common:states.settingsSaved'), 'success', 2000);
    } catch (err) { if (current()) setSaveError(describeError(err)); }
    finally { if (current()) setSaving(false); }
  };
  const handleReset = () => {
    setVisibility(space.visibility); setDescription(space.description ?? ''); setSaveError('');
  };

  return (
    <section className="space-y-5">
      <h2 className="text-lg font-semibold text-txt-primary">{t('spaces:settings.access.title')}</h2>
      <div>
        <div className="text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1">{t('spaces:settings.access.visibility.label')}</div>
        <p className="text-xs text-txt-tertiary mb-2.5">{t('spaces:settings.access.visibility.hint')}</p>
        <div className="rounded-lg bg-tint/[0.02] p-4 space-y-1.5">
          {visibilityOptions.map(opt => (
            <label key={opt.value} className={`flex items-start gap-3 p-2.5 rounded cursor-pointer transition-colors ${visibility === opt.value ? 'bg-interactive-selected' : 'hover:bg-interactive-hover'}`}>
              <input type="radio" name="visibility" value={opt.value} checked={visibility === opt.value}
                onChange={() => setVisibility(opt.value)} className="mt-0.5 accent-accent-primary" />
              <div>
                <div className="text-sm font-medium text-txt-primary">{opt.label}</div>
                <div className="text-xs text-txt-tertiary mt-0.5">{opt.desc}</div>
              </div>
            </label>
          ))}
        </div>
      </div>
      <div>
        <div className="text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1">{t('spaces:settings.access.description.label')}</div>
        <p className="text-xs text-txt-tertiary mb-2.5">{t('spaces:settings.access.description.hint')}</p>
        <div className="rounded-lg bg-tint/[0.02] p-4">
          <textarea value={description} onChange={e => setDescription(e.target.value.slice(0, DESCRIPTION_MAX_LENGTH))}
            placeholder={t('spaces:settings.access.description.placeholder')} rows={3} className="input-standard w-full resize-none" />
          <div className="text-[11px] text-txt-tertiary text-right mt-1.5">
            {t('spaces:settings.access.description.counter', { length: description.length, max: DESCRIPTION_MAX_LENGTH })}
          </div>
        </div>
      </div>
      {saveError && <div className="p-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-sm">{saveError}</div>}
      {(visibility === 'request' || space.visibility === 'request') && <JoinRequestsSection spaceId={spaceId} />}
      {hasChanges && (
        <div className="sticky bottom-0 z-10 pointer-events-none">
          <div className="flex justify-center pt-3 pb-1">
            <div className="glass-bubble rounded-full px-4 py-2 flex items-center gap-2 animate-slide-up pointer-events-auto">
              <button onClick={handleReset} className="px-3 py-1 touch:min-h-10 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors">{t('common:actions.reset')}</button>
              <button onClick={handleSave} disabled={saving} className="px-3 py-1.5 touch:min-h-10 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-full transition-colors disabled:opacity-50">
                {saving ? t('common:states.saving') : t('common:actions.save')}
              </button>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}

export function JoinRequestsSection({ spaceId }: { spaceId: string }) {
  const revision = useAuthStore(s => s.sessionRevision);
  return <JoinRequestsContent key={JSON.stringify([revision, spaceId])} spaceId={spaceId} revision={revision} />;
}

function JoinRequestsContent({ spaceId, revision }: { spaceId: string; revision: number }) {
  const { t } = useTranslation(['spaces', 'common']);
  const [requests, setRequests] = useState<JoinRequest[]>([]);
  const f = useFormatters();
  const [loading, setLoading] = useState(true);
  const [actionError, setActionError] = useState('');
  const generation = useRef(0);
  const latestFetch = useRef(0);
  const decided = useRef(new Set<string>());
  const listRevision = useJoinRequestStore(s => s.revisions[spaceId] ?? 0);
  const shownRevision = useRef(listRevision);

  useEffect(() => {
    let cancelled = false;
    const current = ++generation.current;
    const fetch = ++latestFetch.current;
    setLoading(true); setRequests([]); setActionError('');
    api.joinRequests.list(spaceId, 'pending').then(({ requests: reqs }) => {
      if (!cancelled && fetch === latestFetch.current && current === generation.current && revision === useAuthStore.getState().sessionRevision) {
        setRequests(reqs); setLoading(false);
      }
    }).catch((err: unknown) => {
      if (!cancelled && fetch === latestFetch.current && current === generation.current && revision === useAuthStore.getState().sessionRevision) {
        setLoading(false); setActionError(describeError(err));
      }
    });
    return () => { cancelled = true; generation.current = current + 1; };
  }, [spaceId, revision]);

  // A request arrived, or another manager let someone in: load again behind the list on screen.
  useEffect(() => {
    if (shownRevision.current === listRevision) return;
    shownRevision.current = listRevision;
    const fetch = ++latestFetch.current;
    const isCurrent = () => fetch === latestFetch.current && revision === useAuthStore.getState().sessionRevision;
    api.joinRequests.list(spaceId, 'pending').then(({ requests: reqs }) => {
      if (!isCurrent()) return;
      // An answer sent before a decision made here still lists that request.
      setRequests(reqs.filter(r => !decided.current.has(r.id))); setLoading(false);
    }).catch((err: unknown) => {
      if (isCurrent()) { setLoading(false); setActionError(describeError(err)); }
    });
  }, [listRevision, spaceId, revision]);

  const handleDecide = async (requestId: string, action: 'accept' | 'decline') => {
    const current = generation.current;
    const isCurrent = () => current === generation.current && revision === useAuthStore.getState().sessionRevision;
    setActionError('');
    try {
      if (!isCurrent()) return;
      await api.joinRequests.decide(spaceId, requestId, action);
      if (!isCurrent()) return;
      decided.current.add(requestId);
      setRequests(prev => prev.filter(r => r.id !== requestId));
    } catch (err) { if (isCurrent()) setActionError(describeError(err)); }
  };

  return (
    <div className="pt-4 border-t border-border-soft">
      <div className="text-[11px] text-txt-tertiary font-semibold uppercase tracking-wider mb-2">{t('spaces:settings.access.requests.title')}</div>
      {actionError && <div className="mb-2 p-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-xs">{actionError}</div>}
      {loading ? (
        <div className="text-sm text-txt-tertiary">{t('common:states.loading')}</div>
      ) : requests.length === 0 ? (
        <div className="text-sm text-txt-tertiary">{t('spaces:settings.access.requests.empty')}</div>
      ) : (
        <div className="space-y-2 max-h-[240px] overflow-y-auto scrollbar-thin">
          {requests.map(req => {
            const user = req.user;
            const displayName = user?.displayName ?? user?.username ?? t('common:states.unknown');
            return (
              <div key={req.id} className="flex items-start gap-3 p-2.5 rounded bg-surface-base">
                <Avatar src={uploadUrl(user?.avatar)} name={displayName} size={32} userId={user?.id} />
                <div className="flex-1 min-w-0">
                  <div className="flex items-center gap-1.5">
                    <span className="text-sm font-medium text-txt-primary truncate">{displayName}</span>
                    {user?.username && <span className="text-xs text-txt-tertiary">@{user.username}</span>}
                  </div>
                  {req.message && <p className="text-xs text-txt-secondary mt-0.5 line-clamp-2">{req.message}</p>}
                  <span className="text-[10px] text-txt-tertiary">{f.formatNumericDate(req.createdAt)}</span>
                </div>
                <div className="flex items-center gap-1 flex-shrink-0">
                  <button onClick={() => handleDecide(req.id, 'accept')} className="p-1.5 touch:p-2.5 rounded text-status-online hover:bg-status-online/20 transition-colors" title={t('common:actions.accept')}>
                    <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z" /></svg>
                  </button>
                  <button onClick={() => handleDecide(req.id, 'decline')} className="p-1.5 touch:p-2.5 rounded text-txt-danger hover:bg-accent-rose/20 transition-colors" title={t('common:actions.decline')}>
                    <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z" /></svg>
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

type SpaceSettingsTab = 'overview' | 'members' | 'roles' | 'bans' | 'soundboard' | 'stickers' | 'games';
const SPACE_SETTINGS_TABS: readonly SpaceSettingsTab[] = ['overview', 'members', 'roles', 'bans', 'soundboard', 'stickers', 'games'];
function isSpaceSettingsTab(value: unknown): value is SpaceSettingsTab {
  return typeof value === 'string' && (SPACE_SETTINGS_TABS as readonly string[]).includes(value);
}

export function SpaceSettingsModal() {
  const { t } = useTranslation(['spaces', 'common']);
  const activeModal = useUIStore(s => s.activeModal);
  const modalData = useUIStore(s => s.modalData);
  const closeModal = useUIStore(s => s.closeModal);
  const isMobile = useUIStore(s => s.isMobile);
  const currentSpaceId = useSpaceStore(s => s.currentSpaceId);
  const spaces = useSpaceStore(s => s.spaces);
  const spacePermissions = useSpaceStore(s => s.spacePermissions);
  const [tab, setTab] = useState<SpaceSettingsTab>('overview');
  const [mobileView, setMobileView] = useState<'tabs' | 'content'>('tabs');
  const isOpen = activeModal === 'spaceSettings';
  const space = spaces.find(s => s.id === currentSpaceId);
  const mySpacePerms = currentSpaceId ? spacePermissions.get(currentSpaceId) : undefined;
  const canManageSpace = hasPermissionBit(mySpacePerms, PermissionBits.MANAGE_SPACE);
  const canManageRoles = hasPermissionBit(mySpacePerms, PermissionBits.MANAGE_ROLES);
  const canBanMembers = hasPermissionBit(mySpacePerms, PermissionBits.BAN_MEMBERS);
  const canManageStickers = hasPermissionBit(mySpacePerms, PermissionBits.CREATE_STICKERS)
    || hasPermissionBit(mySpacePerms, PermissionBits.MANAGE_STICKERS);
  const requestedTab = isOpen ? modalData.tab : undefined;

  useEffect(() => {
    if (!isOpen) return;
    const allowed: Record<SpaceSettingsTab, boolean> = {
      overview: true, soundboard: canManageSpace, stickers: canManageStickers, games: canManageSpace, members: true, roles: canManageRoles, bans: canBanMembers,
    };
    const deepLinked = isSpaceSettingsTab(requestedTab) && allowed[requestedTab];
    setTab(deepLinked ? requestedTab : 'overview');
    setMobileView(deepLinked ? 'content' : 'tabs');
    // Only the opening decides the tab, not later permission updates.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isOpen, requestedTab]);

  if (!space || !currentSpaceId) return null;
  const tabClass = (target: SpaceSettingsTab) =>
    `w-full text-left px-3 py-2 touch:min-h-11 rounded-md text-sm transition-colors ${tab === target ? 'bg-interactive-selected text-txt-primary font-medium' : 'text-txt-tertiary hover:text-txt-secondary hover:bg-interactive-hover'}`;
  const handleTabClick = (target: SpaceSettingsTab) => {
    setTab(target); if (isMobile) setMobileView('content');
  };
  const spaceCard = (
    <div className="glass-bubble rounded-lg p-3 flex items-center gap-3">
      <Avatar src={space.icon} name={space.name} size={36} userId={space.id} avatarColor={space.avatarColor} palette="space" />
      <div className="min-w-0"><div className="text-sm font-medium text-txt-primary truncate">{space.name}</div></div>
    </div>
  );
  const navigation = (
    <div className="glass-bubble rounded-lg p-2 flex-1 min-h-0 overflow-y-auto scrollbar-thin flex flex-col">
      <div className="text-[10px] font-semibold text-txt-tertiary uppercase tracking-wider px-3 py-1">{t('spaces:settings.nav.general')}</div>
      <button onClick={() => handleTabClick('overview')} className={tabClass('overview')}>{t('spaces:settings.nav.tabs.overview')}</button>
      {canManageSpace && <button onClick={() => handleTabClick('soundboard')} className={tabClass('soundboard')}>{t('spaces:soundboardTab')}</button>}
      {canManageStickers && <button onClick={() => handleTabClick('stickers')} className={tabClass('stickers')}>{t('spaces:stickers.title')}</button>}
      <div className="border-t border-tint/[0.04] my-2 mx-2" />
      <div className="text-[10px] font-semibold text-txt-tertiary uppercase tracking-wider px-3 py-1">{t('spaces:settings.nav.management')}</div>
      <button onClick={() => handleTabClick('members')} className={tabClass('members')}>{t('common:labels.members')}</button>
      {canManageRoles && <button onClick={() => handleTabClick('roles')} className={tabClass('roles')}>{t('spaces:settings.nav.tabs.roles')}</button>}
      {canBanMembers && <button onClick={() => handleTabClick('bans')} className={tabClass('bans')}>{t('spaces:settings.nav.tabs.bans')}</button>}
      {canManageSpace && <button onClick={() => handleTabClick('games')} className={tabClass('games')}>{t('spaces:settings.nav.tabs.games')}</button>}
    </div>
  );

  return (
    <Modal isOpen={isOpen} onClose={closeModal} size="settings" mobileStyle="fullscreen">
      <div className="flex h-full">
        <div className="hidden desktop:flex w-52 flex-shrink-0 flex-col p-4 gap-3">{spaceCard}{navigation}</div>
        {isMobile && mobileView === 'tabs' && <div className="flex-1 overflow-y-auto p-4 space-y-3">{spaceCard}{navigation}</div>}
        {(!isMobile || mobileView === 'content') && (
          <div className="flex-1 min-w-0 overflow-y-auto scrollbar-thin py-6">
            <div className="px-6 max-w-[640px] mx-auto">
              {isMobile && (
                <button onClick={() => setMobileView('tabs')} className="flex items-center gap-1.5 text-txt-tertiary hover:text-txt-secondary mb-4 text-sm" aria-label={t('spaces:settings.backAria')}>
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M20 11H7.83l5.59-5.59L12 4l-8 8 8 8 1.41-1.41L7.83 13H20v-2z" /></svg>
                  {t('spaces:settings.title')}
                </button>
              )}
              <SettingsPanelSuspense key={tab}>
                {tab === 'overview' && (
                  <OverviewPanel spaceId={currentSpaceId}>
                    {canManageSpace && <AccessPanel key={currentSpaceId} spaceId={currentSpaceId} />}
                    {canManageSpace && <AfkPanel spaceId={currentSpaceId} />}
                  </OverviewPanel>
                )}
                {tab === 'soundboard' && canManageSpace && <SoundboardPanel spaceId={currentSpaceId} />}
                {tab === 'stickers' && canManageStickers && <StickerPackPanel spaceId={currentSpaceId} />}
                {tab === 'members' && <MembersPanel spaceId={currentSpaceId} />}
                {tab === 'roles' && canManageRoles && <RolesPanel spaceId={currentSpaceId} />}
                {tab === 'bans' && canBanMembers && <BansPanel spaceId={currentSpaceId} />}
                {tab === 'games' && canManageSpace && <SpaceGamesPanel spaceId={currentSpaceId} />}
              </SettingsPanelSuspense>
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
}
