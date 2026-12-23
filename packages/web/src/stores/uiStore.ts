import { create } from 'zustand';
import { persist, createJSONStorage } from 'zustand/middleware';
import type { User } from '@veyvox/shared';
import type { AnchorRect, Placement } from '../hooks/useFloatingPosition';
import { RIGHT_PANEL_DEFAULT_WIDTH, clampRightPanelWidth } from '../utils/rightPanelResize';
import { LEFT_PANEL_DEFAULT_WIDTH, clampLeftPanelWidth } from '../utils/leftPanelResize';
import type { ContextMenuItem } from './contextMenuStore';

type ModalType =
  | 'createSpace'
  | 'joinSpace'
  | 'createChannel'
  | 'createCategory'
  | 'invite'
  | 'inviteFriend'
  | 'userSettings'
  | 'spaceSettings'
  | 'channelSettings'
  | 'categorySettings'
  | 'imagePreview'
  | 'newDm'
  | 'addDmMember'
  | 'groupDmSettings'
  | 'userProfile'
  | 'memberRoles'
  | 'games'
  | 'bookmarks'
  | null;

/**
 * The menu of the image preview when the image belongs to something more
 * than itself (a message): the opener builds it, so the preview offers the
 * same actions as a right click on the image where it was opened.
 */
export interface ImagePreviewMenuSource {
  /** Whoever opened the preview; only it can take the preview back. */
  owner: object;
  /** The whole menu, built when it opens so it reflects the current state. */
  buildItems: () => ContextMenuItem[];
}

/**
 * The space member a profile was opened for: the space, and that member's user
 * native account ID. Surfaces that know they are showing a space member pass
 * it so the profile can show the member's roles; everywhere else leaves it out.
 */
export interface ProfileMemberContext {
  spaceId: string;
  userId: string;
}

/** What the desktop profile card offers beyond the profile itself. */
export interface ProfileCardOptions {
  /**
   * Let the signed-in user change their status from the card. Only the user
   * area at the bottom of the channel sidebar asks for it; the card shows it
   * only when it depicts the signed-in user. The mobile profile screen has no
   * picker (the status is changed in settings there).
   */
  statusPicker?: boolean;
}

interface MobileStackEntry {
  screen: string;
  params?: Record<string, string>;
}

export interface ToastAction {
  label: string;
  onClick: () => void;
}

interface Toast {
  id: string;
  message: string;
  type: 'info' | 'warning' | 'success';
  action?: ToastAction;
}

interface UIState {
  sidebarOpen: boolean;
  memberListOpen: boolean;
  /** True where the window has no room for the right column beside the chat
   *  (`isCompactViewport`): the column is then a drawer over it. */
  compactLayout: boolean;
  /** Whether that drawer is open. Not persisted, and apart from
   *  `memberListOpen`: rotating a tablet back must bring the column back. */
  rightDrawerOpen: boolean;
  /** Right-column panel width in CSS layout pixels, shared by the space
   *  member list, the group-DM roster, and the friends activity list. Resized
   *  via the drag handle on the column's left border (drag, arrow keys,
   *  double-click resets); persisted alongside memberListOpen below. */
  rightPanelWidth: number;
  /** Left-column width in CSS layout pixels — the 72px space rail plus the
   *  channel list / home DM list beside it (one grid track, one width).
   *  Resized via the drag handle on the column's right border (drag, arrow
   *  keys, double-click resets); persisted alongside memberListOpen. */
  leftPanelWidth: number;
  activeModal: ModalType;
  modalData: Record<string, unknown>;
  isMobile: boolean;
  showDms: boolean;
  imagePreviewUrl: string | null;
  imagePreviewMenuSource: ImagePreviewMenuSource | null;
  userProfilePopout: {
    user: User | null;
    /** Rect of the element the card was opened from. The card places itself off
     *  this rect once it knows its own measured size — callers never compute
     *  coordinates, so no surface can drift by re-anchoring to itself. */
    anchor: AnchorRect | null;
    placement: Placement;
    member: ProfileMemberContext | null;
    /** Offer the status picker on the card (`ProfileCardOptions`). */
    statusPicker: boolean;
  };
  toasts: Toast[];
  toggleSidebar: () => void;
  toggleMemberList: () => void;
  setCompactLayout: (compact: boolean) => void;
  setRightDrawerOpen: (open: boolean) => void;
  setRightPanelWidth: (width: number) => void;
  setLeftPanelWidth: (width: number) => void;
  openModal: (modal: ModalType, data?: Record<string, unknown>) => void;
  closeModal: () => void;
  setIsMobile: (isMobile: boolean) => void;
  setShowDms: (show: boolean) => void;
  /** Shows `url` full screen. Without `menuSource` its menu has the image actions only. */
  openImagePreview: (url: string, menuSource?: ImagePreviewMenuSource) => void;
  closeImagePreview: () => void;
  /** Show a native profile anchored to its trigger, with optional space roles. */
  openUserProfile: (user: User, anchor: AnchorRect, placement?: Placement, member?: ProfileMemberContext, options?: ProfileCardOptions) => void;
  /**
   * Closes the preview if `owner` opened it: the opener is going away (its
   * message was deleted or left the screen), so its menu would act on nothing.
   */
  closeImagePreviewOf: (owner: object) => void;
  closeUserProfile: () => void;
  addToast: (message: string, type?: 'info' | 'warning' | 'success', duration?: number, action?: ToastAction) => void;
  removeToast: (id: string) => void;
  lastChannelPerSpace: Record<string, string>;
  setLastChannel: (spaceId: string, channelId: string) => void;
  voiceChatOpen: boolean;
  voiceFullscreen: boolean;
  pipCollapsed: boolean;
  toggleVoiceChat: () => void;
  toggleVoiceFullscreen: () => void;
  setVoiceFullscreen: (fullscreen: boolean) => void;
  setPipCollapsed: (collapsed: boolean) => void;
  floatingPanelHeight: number;
  setFloatingPanelHeight: (height: number) => void;

  // Mobile navigation
  mobileScreen: 'spaces' | 'dms' | 'you';
  mobileStack: MobileStackEntry[];
  setMobileTab: (tab: 'spaces' | 'dms' | 'you') => void;
  pushMobileScreen: (screen: string, params?: Record<string, string>) => void;
  popMobileScreen: () => void;

}

/**
 * Persist-schema migration for `backspace-ui-settings` (zustand persist).
 * v0 → v1: the space member list width (`memberListWidth`) became the shared
 * right-column width (`rightPanelWidth`) when the group-DM roster and the
 * friends activity list joined the same resizable column. The stored value
 * keeps its meaning and its clamps; nothing else moves.
 */
export function migrateUiSettings(persisted: unknown, version: number): Partial<UIState> {
  const state = (persisted ?? {}) as Partial<UIState> & { memberListWidth?: unknown };
  if (version < 1 && typeof state.memberListWidth === 'number') {
    const { memberListWidth, ...rest } = state;
    return { ...rest, rightPanelWidth: clampRightPanelWidth(memberListWidth) };
  }
  return state;
}

/** Whether the right column is showing, as a column or as a drawer. */
export const selectRightPanelOpen = (state: Pick<UIState, 'memberListOpen' | 'compactLayout' | 'rightDrawerOpen'>): boolean =>
  state.compactLayout ? state.rightDrawerOpen : state.memberListOpen;

export const useUIStore = create<UIState>()(
  persist(
    (set, get) => ({
      sidebarOpen: true,
      memberListOpen: true,
      compactLayout: false,
      rightDrawerOpen: false,
      rightPanelWidth: RIGHT_PANEL_DEFAULT_WIDTH,
      leftPanelWidth: LEFT_PANEL_DEFAULT_WIDTH,
      activeModal: null,
      modalData: {},
      isMobile: false,
      showDms: false,
      imagePreviewUrl: null,
      imagePreviewMenuSource: null,
      userProfilePopout: {
        user: null,
        anchor: null,
        placement: 'right',
        member: null,
        statusPicker: false,
      },
      toasts: [],

      toggleSidebar: () => set((state) => ({ sidebarOpen: !state.sidebarOpen })),
      toggleMemberList: () => set((state) => (state.compactLayout
        ? { rightDrawerOpen: !state.rightDrawerOpen }
        : { memberListOpen: !state.memberListOpen })),
      setCompactLayout: (compact) => {
        if (get().compactLayout !== compact) set({ compactLayout: compact, rightDrawerOpen: false });
      },
      setRightDrawerOpen: (open) => {
        if (get().rightDrawerOpen !== open) set({ rightDrawerOpen: open });
      },
      // Clamp on write: drag deltas, keyboard steps, and even a corrupted
      // persisted value must all land inside [MIN, MAX] (utils/rightPanelResize).
      setRightPanelWidth: (width) => set({ rightPanelWidth: clampRightPanelWidth(width) }),
      // Same contract for the left column (utils/leftPanelResize).
      setLeftPanelWidth: (width) => set({ leftPanelWidth: clampLeftPanelWidth(width) }),

      openModal: (modal, data = {}) => set({ activeModal: modal, modalData: data }),
      closeModal: () => set({ activeModal: null, modalData: {} }),

      setIsMobile: (isMobile) => {
        const prev = get().isMobile;
        if (prev === isMobile) return;
        if (isMobile) {
          set({ isMobile, sidebarOpen: false, memberListOpen: false });
        } else {
          // On desktop transition: restore sidebar, clear mobile nav state
          // memberListOpen is NOT reset here — it keeps its persisted/toggled value
          set({ isMobile, sidebarOpen: true, mobileScreen: 'spaces' as const, mobileStack: [] });
        }
      },

      setShowDms: (show) => set({ showDms: show }),

      openImagePreview: (url, menuSource) => set({
        activeModal: 'imagePreview',
        imagePreviewUrl: url,
        imagePreviewMenuSource: menuSource ?? null,
      }),
      closeImagePreview: () => set({ activeModal: null, imagePreviewUrl: null, imagePreviewMenuSource: null }),
      closeImagePreviewOf: (owner) => {
        const { imagePreviewMenuSource, activeModal } = get();
        if (imagePreviewMenuSource?.owner !== owner) return;
        set({
          // Another dialog may have replaced the preview since; that one stays.
          activeModal: activeModal === 'imagePreview' ? null : activeModal,
          imagePreviewUrl: null,
          imagePreviewMenuSource: null,
        });
      },

      openUserProfile: (user, anchor, placement = 'right', member, options) => {
        if (get().isMobile) {
          // On mobile, push a full-screen user profile instead of a positioned popout
          const params: Record<string, string> = { userId: user.id };
          if (member) {
            params.spaceId = member.spaceId;
            params.memberUserId = member.userId;
          }
          set((state) => ({
            mobileStack: [...state.mobileStack, { screen: 'user-profile', params }],
          }));
          history.pushState({ mobileScreen: 'user-profile', mobileDepth: get().mobileStack.length }, '');
        } else {
          set({ userProfilePopout: { user, anchor, placement, member: member ?? null, statusPicker: options?.statusPicker ?? false } });
        }
      },
      closeUserProfile: () => set({
        userProfilePopout: { user: null, anchor: null, placement: 'right', member: null, statusPicker: false }
      }),

      addToast: (message, type = 'info', duration = 5000, action) => {
        const id = Date.now().toString(36) + Math.random().toString(36).slice(2);
        set((state) => ({ toasts: [...state.toasts, { id, message, type, action }] }));
        // A duration of 0 means the toast stays until the viewer dismisses it.
        // An actionable toast that vanishes on a timer is worse than none: the
        // action is the whole point, and five seconds is not enough to notice a
        // toast, read it, and decide to click it.
        if (duration > 0) {
          setTimeout(() => {
            set((state) => ({ toasts: state.toasts.filter(t => t.id !== id) }));
          }, duration);
        }
      },
      removeToast: (id) => set((state) => ({ toasts: state.toasts.filter(t => t.id !== id) })),

      lastChannelPerSpace: {},
      setLastChannel: (spaceId, channelId) => set((state) => ({
        lastChannelPerSpace: { ...state.lastChannelPerSpace, [spaceId]: channelId },
      })),

      voiceChatOpen: false,
      voiceFullscreen: false,
      pipCollapsed: false,
      toggleVoiceChat: () => set((state) => ({ voiceChatOpen: !state.voiceChatOpen })),
      toggleVoiceFullscreen: () => set((state) => ({ voiceFullscreen: !state.voiceFullscreen })),
      setVoiceFullscreen: (fullscreen) => set({ voiceFullscreen: fullscreen }),
      setPipCollapsed: (collapsed) => set({ pipCollapsed: collapsed }),
      floatingPanelHeight: 140,
      setFloatingPanelHeight: (height) => set({ floatingPanelHeight: height }),

      mobileScreen: 'spaces',
      mobileStack: [],

      setMobileTab: (tab) => set({ mobileScreen: tab, mobileStack: [] }),

      pushMobileScreen: (screen, params) => {
        set((state) => ({
          mobileStack: [...state.mobileStack, { screen, params }],
        }));
        // One history entry per screen, so the phone's back button closes it (utils/mobileHistory.ts)
        history.pushState({ mobileScreen: screen, mobileDepth: get().mobileStack.length }, '');
      },

      popMobileScreen: () => {
        const state = get();
        if (state.mobileStack.length === 0) return;
        set({ mobileStack: state.mobileStack.slice(0, -1) });
        // Leaves the history alone: a back button calls goBackMobile (utils/mobileHistory.ts).
      },

    }),
    {
      name: 'backspace-ui-settings',
      version: 1,
      storage: createJSONStorage(() => localStorage),
      partialize: (state) => ({
        memberListOpen: state.memberListOpen,
        rightPanelWidth: state.rightPanelWidth,
        leftPanelWidth: state.leftPanelWidth,
        lastChannelPerSpace: state.lastChannelPerSpace,
      }),
      migrate: migrateUiSettings,
    }
  )
);
