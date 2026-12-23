import { SIDEBAR_DM_LIMIT } from '@veyvox/shared';
import i18n from '../../i18n';
import { describeError } from '../../i18n/errors';
import type { ContextMenuAction } from '../../stores/contextMenuStore';
import { useSidebarDmStore } from '../../stores/sidebarDmStore';
import { useUIStore } from '../../stores/uiStore';

/**
 * The entry of a conversation's menu that keeps it in the space sidebar, or
 * no longer. Not a pin: that word is for messages (dm-system.md, "Pins").
 */
export function sidebarDmMenuItem(dmChannelId: string): ContextMenuAction {
  const { kept, setKept } = useSidebarDmStore.getState();
  const isKept = kept.includes(dmChannelId);
  return {
    key: 'keep-in-sidebar',
    type: 'action',
    label: isKept ? i18n.t('spaces:sidebar.keptDms.remove') : i18n.t('spaces:sidebar.keptDms.keep'),
    disabled: !isKept && kept.length >= SIDEBAR_DM_LIMIT,
    icon: (
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
        <rect x="3" y="4" width="18" height="16" rx="2" />
        <path d="M9 4v16" />
      </svg>
    ),
    onClick: () => {
      setKept(dmChannelId, !isKept).catch((error: unknown) => useUIStore.getState().addToast(describeError(error), 'warning'));
    },
  };
}
