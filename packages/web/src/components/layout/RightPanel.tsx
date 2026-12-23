import React, { useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { MemberSidebar } from './MemberSidebar';
import { ActivityPanel } from './ActivityPanel';
import { DmRosterPanel } from './DmRosterPanel';
import { selectRightPanelOpen, useUIStore } from '../../stores/uiStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useChatStore } from '../../stores/chatStore';
import { useBackLayer } from '../../hooks/useBackLayer';

function RightPanelContent() {
  const showDms = useUIStore((s) => s.showDms);
  const open = useUIStore(selectRightPanelOpen);
  const currentSpaceId = useSpaceStore((s) => s.currentSpaceId);
  const dmChannels = useSpaceStore((s) => s.dmChannels);
  const currentChannelId = useChatStore((s) => s.currentChannelId);

  // In the DM view (showDms or no current space), the right column is normally
  // the activity panel. The exception is group DMs while the user has the
  // member list toggled on — then we swap in DmRosterPanel, which itself
  // returns null if any of its preconditions are unmet.
  if (showDms || !currentSpaceId) {
    const dmChannel = dmChannels.find((dm) => dm.id === currentChannelId);
    const isGroupDm = !!dmChannel?.ownerId;
    if (isGroupDm && open) {
      return <DmRosterPanel />;
    }
    return <ActivityPanel />;
  }

  return <MemberSidebar />;
}

/**
 * The right column. Where the window has no room for a third column (a tablet
 * held upright, a narrow window) it slides over the conversation instead, and
 * a tap beside it, Escape, or opening another conversation puts it away.
 */
export function RightPanel() {
  const { t } = useTranslation('common');
  const compact = useUIStore((s) => s.compactLayout);
  const open = useUIStore((s) => s.rightDrawerOpen);
  const setOpen = useUIStore((s) => s.setRightDrawerOpen);
  const currentSpaceId = useSpaceStore((s) => s.currentSpaceId);
  const currentChannelId = useChatStore((s) => s.currentChannelId);

  useEffect(() => { setOpen(false); }, [currentSpaceId, currentChannelId, setOpen]);

  const showDrawer = compact && open;
  useBackLayer(showDrawer, () => setOpen(false));
  useEffect(() => {
    if (!showDrawer) return;
    const onKeyDown = (event: KeyboardEvent) => {
      // A menu, card or dialog opened from the drawer closes first.
      if (event.key === 'Escape' && !event.defaultPrevented) setOpen(false);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [showDrawer, setOpen]);

  if (!compact) return <RightPanelContent />;
  if (!open) return null;

  return (
    <>
      <button
        type="button"
        tabIndex={-1}
        aria-label={t('actions.close')}
        onClick={() => setOpen(false)}
        className="absolute inset-0 z-[130] bg-black/40 animate-fade-in cursor-default"
      />
      <div data-right-drawer className="absolute inset-y-0 right-0 z-[130] flex max-w-[85%] shadow-elevation-high animate-slide-in-right">
        <RightPanelContent />
      </div>
    </>
  );
}
