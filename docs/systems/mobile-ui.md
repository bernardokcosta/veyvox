# Mobile & Responsive UI System

> This file specifies the **responsive web shell** (`MobileShell`) used in
> mobile browsers and the Android APK. The Android WebView host is described
> in [mobile-native.md](mobile-native.md).

Source files:
- `packages/web/src/components/layout/MobileShell.tsx` — Root mobile container: three tabs, screen stack, swipe gesture, browser history sync
- `packages/web/src/components/layout/MobileScreenStack.tsx` — Push/pop animation state machine with CSS slide transitions
- `packages/web/src/components/layout/MobileBottomNav.tsx` — Tab bar with unread badge counts, hidden when stack non-empty
- `packages/web/src/components/layout/MobileScreenHeader.tsx` — Reusable back-arrow header for pushed screens
- `packages/web/src/components/layout/MobileChatScreen.tsx` — Channel/DM chat view with MessageList and MessageInput
- `packages/web/src/components/layout/MobileDmsScreen.tsx` — DM list with online friends row, unread indicators, FAB for new DM
- `packages/web/src/components/layout/MobileSpacesScreen.tsx` — Space strip + channel list (split-pane), folder support, voice user rows
- `packages/web/src/components/layout/MobileYouScreen.tsx` — User profile card, action rows, logout
- `packages/web/src/components/layout/MobileSettingsScreen.tsx` — Settings hub and direct-panel rendering via `initialPanel` prop
- `packages/web/src/components/layout/MobileInstancePanel.tsx` — Native admin hub (General, Registration, Streaming, Storage, Games, Updates, Users)
- `packages/web/src/components/layout/MobileMembersScreen.tsx` — Space member list grouped by role, with activity cards
- `packages/web/src/components/layout/MobileGroupDmInfo.tsx` — Group DM info and management screen
- `packages/web/src/components/layout/MobileUserProfileScreen.tsx` — Profile screen (hosts `UserProfileModal`)
- `packages/web/src/components/bookmarks/MobileBookmarksScreen.tsx` — Bookmarks screen
- `packages/web/src/components/layout/MobileVoiceFullScreen.tsx` — Full-screen voice call view with participant grid and control bar
- `packages/web/src/components/layout/MobileVoiceMiniBar.tsx` — Persistent mini-bar overlay during voice calls
- `packages/web/src/components/layout/MobileFolderSheet.tsx` — Bottom sheet for space folder contents, rename, color, ungroup
- `packages/web/src/utils/mobileHistory.ts`, `packages/web/src/hooks/useMobileRouteSync.ts` — Browser history and deep links
- `packages/web/src/hooks/useSwipeGesture.ts` — Edge swipe-back touch gesture hook
- `packages/web/src/hooks/useDragToClose.ts`: bottom-sheet drag-down-to-dismiss gesture hook (shared by `MobilePickerSheet`, `MobileVoiceJoinSheet`, `MobileFolderSheet`, `ScreenShareSheet`)
- `packages/web/src/hooks/useVisualViewportInset.ts` — Returns the bottom inset that floating overlays must use to sit above the iOS soft keyboard (when open) or above the home-indicator safe area (when closed). Used by `MessageInput` for the floating composer-bubble's `bottom` value.
- `packages/web/src/stores/uiStore.ts` — Mobile navigation state (mobileScreen, mobileStack, push/pop actions)

Cross-references:
- Surface/glass tiers, animations, input classes: see `docs/systems/design-system.md`
- Voice call state machine, LiveKit integration: see `docs/systems/voice.md`
- Desktop three-column layout (AppLayout): see `docs/systems/design-system.md`
- Interface scale, the coordinate model, `layoutPixels` / `visualPixels`: see `docs/systems/design-system.md`

## Tablets

A tablet is not a phone: it gets the desktop layout of `AppLayout`, without a
mouse or keyboard. What it needs beyond that layout is in design-system.md
("Touch", and the right drawer under "Layout"). Test it upright and on its side.

## Games in calls

The signal icon in the `MobileVoiceFullScreen` header opens the same connection
inspector as desktop (`ConnectionInfoPopover`, see `voice.md`).

The control bar's `GamesButton` shows in space voice channels when the server
supports games, never in DM calls. It opens `GamesPicker`, the shared modal as a
bottom sheet, which lists the games enabled for the space. A game with active
rooms lists them (join one or create another); otherwise choosing it creates a
room and joins it. The player then lands on `voice-full`, without a second entry
when it is already on top. The picker closes when the call, the account or the
connection changes.

Active rooms are `GameTile` cards in the same `VoiceGrid` as desktop, with an
explicit Join. The joined game fills `GameStage` in the grid, while `GameSession`,
mounted once in `AppLayout`, owns the sandboxed iframe, so minimizing the game or
the call does not reload it. See [games-platform.md](games-platform.md).

`MobileScreenStack` supplies the `MobileScreenVisibility` context: only the
settled current top screen (or uncovered settled root) is true. Retained, incoming
and outgoing screens are false, including the 200ms pop delay.
`MobileUserProfileScreen` reads it through `useMobileScreenVisible`.

---

## Responsive Breakpoint

Detection is in `AppLayout.tsx`:

```ts
const checkMobile = () => setIsMobile(isMobileViewport());
// Called on mount + resize listener
```

| Breakpoint | Value | Layout |
|------------|-------|--------|
| Desktop | `>= 768` layout px **and** `innerWidth >= 600` **and** not a phone screen | AppLayout three-column grid (sidebar + chat + member list) |
| Mobile | `< 768` layout px **or** `innerWidth < 600` **or** a phone screen (shorter side under 600 px) | MobileShell (tab bar + screen stack) |

`AppLayout` conditionally renders `<MobileShell />` when `isMobile === true`. Modals render globally in both modes, except those the mobile shell has a screen for: `UserSettingsModal`, `MemberRolesModal`, `PictureInPicture` and `UserProfilePopoutLayer` mount on desktop only.

### One shared predicate, with a narrow-viewport guard

The main threshold is in **layout** pixels. The interface-scale
setting applies CSS `zoom` to the root element, so `innerWidth` reports visual
pixels while CSS lengths are layout pixels; at 200% a 1280 px window is a 640 px
layout viewport and belongs in MobileShell. `isMobileViewport()` in
`platform/interfaceScale.ts` divides by the scale factor, and layout code that
needs the breakpoint should call it rather than compare `innerWidth` itself.
It also keeps `window.innerWidth < 600` mobile regardless of scale: at 50%, a
390px phone has 780 layout pixels but must not switch into the desktop shell.
The shorter side of `window.screen` decides for phones, so turning one on its
side keeps the mobile shell instead of loading a desktop layout 360 px high.
(`platform/clientKind.ts`
deliberately keeps raw `innerWidth`, since it reports the physical device at
WebSocket auth rather than the scaled layout.)

CSS media queries do not see root zoom, so `md:` and friends would disagree with
`isMobile` at any scale other than 100%. Instead, `initializeInterfaceScale()`
maintains `html[data-viewport="mobile|desktop"]` from the same
`isMobileViewport()` call, on resize and on scale change, and a `desktop:`
Tailwind variant resolves to `html[data-viewport="desktop"] &`.

- **Use `desktop:`** for anything inside the app shell.
- **Do not use `sm:`/`md:`/`lg:`/`xl:`/`2xl:`.** `platform/viewportTokens.test.ts`
  fails the build on them outside `components/auth/`, which has no JS layout
  branch to disagree with.
- **Do not use raw `vh`/`vw`/`dvh`/`dvw` or `env()`.** Use `--app-vh`,
  `--app-dvh`, `--app-vw`, `--safe-top`, `--safe-bottom` and `--keyboard-inset`,
  which divide by `--interface-scale`. The same test enforces this.

See `design-system.md` for the coordinate model and the `layoutPixels` /
`visualPixels` conversion rules.

### Desktop-to-Mobile Transition (`uiStore:setIsMobile`)

| Direction | State changes |
|-----------|--------------|
| **To mobile** (`isMobile: true`) | `sidebarOpen: false`, `memberListOpen: false` |
| **To desktop** (`isMobile: false`) | `sidebarOpen: true`, `mobileScreen: 'spaces'`, `mobileStack: []` (memberListOpen retains its persisted value) |

The `setIsMobile` function is a no-op if the value hasn't changed (`prev === isMobile` guard).

---

## Architecture Overview

```
MobileShell (flex column, full height; see "Safe Area Handling")
  +-- MobileScreenStack (flex-1, relative, overflow-hidden)
  |     +-- Root screen (spaces | dms | you) — always rendered, visibility-hidden when covered
  |     +-- Stacked screens (absolute inset-0, bg-surface-base, z-10)
  +-- MobileVoiceMiniBar (conditional: in a voice channel or DM call && voice-full not on top)
  +-- MobileBottomNav (glass-bubble tab bar, hidden when stack non-empty)
```

---

## Mobile Navigation State (`uiStore`)

### Data Types

```ts
interface MobileStackEntry {
  screen: string;           // Screen key from screenMap
  params?: Record<string, string>;  // e.g., { channelId, spaceId }
}

// State
mobileScreen: 'spaces' | 'dms' | 'you';  // Active root tab
mobileStack: MobileStackEntry[];           // Push/pop stack
```

### Actions

| Action | Behavior |
|--------|----------|
| `setMobileTab(tab)` | Sets `mobileScreen` to tab, clears `mobileStack` to `[]` |
| `pushMobileScreen(screen, params?)` | Appends entry to `mobileStack`, calls `history.pushState({ mobileScreen, mobileDepth }, '')` |
| `popMobileScreen()` | Removes last entry from `mobileStack` (no-op if empty). Does NOT touch the history; back buttons call `goBackMobile()` |

### Browser History Integration

File: `utils/mobileHistory.ts`. One back press (the phone's button, the browser's, or `web.goBack()` in the Android app) closes one thing: the top layer first, then the top screen.

- **A screen owns one history entry.** `pushMobileScreen` writes `{ mobileScreen, mobileDepth }`, where `mobileDepth` is the number of screens open at that entry.
- **A layer owns one same-URL entry**, `{ backLayer: id }`. `useBackLayer(open, onClose)` makes it, on a phone or a tablet. The drawer, menus and popovers of the desktop layout use it for tablets. `Modal`, `ConfirmDialog`, `ImagePreview`, the dialogs with a shell of their own (sticker store and pack editor, image crop, account deletion, ownership transfer), `MobilePickerSheet`, `MobileFolderSheet`, `MobileVoiceJoinSheet`, `ScreenShareSheet`, the Add Space sheet (from `MobileSpacesScreen`) and the mobile context menu (and its submenu) use it. **A new dialog or sheet that does not render through one of these must call the hook.** A layer that is still open 400 ms after a back press (it refused to close) gets an entry again.
- **What the interface closes gives its entry back.** A layer closed by a tap calls `history.back()` on the next task, and only if its entry is still the current one, so a `navigate` in the same click is not undone. A dialog that opens in the same tick takes over the entry.
- **An abandoned entry is passed over.** When a back press lands on the entry of a closed layer, or on one with more `mobileDepth` than there are screens, the module goes back once more, so no press does nothing.
- **Back buttons** in headers call `goBackMobile()`, which goes through the history when the current entry is the top screen's. The edge swipe calls `swipeBackMobile()`, which closes a layer first. Do not wire a button to `popMobileScreen`.
- **Lists and tabs navigate in place.** A tap on a channel or DM, and the bottom tabs, use `navigate(url, { replace: true })`: the chat screen makes the only entry, and back does not walk through tabs.

`MobileShell` mounts the `popstate` listener (`watchMobileBack`), and so does `AppLayout` on a tablet. Elsewhere (desktop, sign-in) layers add nothing to the history.

### Deep Link Reconstruction

`useMobileRouteSync(pathname, navigationType)` watches the address for `/channels/:spaceId/:channelId` and shows its `channel-chat` screen, both on mount (deep link, reload) and after a navigation in the app (`joinByCode` flows, profile "Message", any `useNavigate(...)` call).

- After a navigation (`PUSH`) the screen takes the entry the navigation made (`openScreenOnCurrentEntry`), so it costs one back press. Jumps and notification clicks do the same.
- On mount it adds an entry, so back leads to the list. After a reload on the entry of a screen it takes that entry.
- Going back (`POP`) never opens a chat.

**Why these dependencies and the idempotency guard exist:**

- The dep array intentionally excludes `mobileStack`. The current stack is read imperatively via `useUIStore.getState()` so that pushing an unrelated screen (e.g. `settings`) does not re-trigger this effect — otherwise we would re-push `channel-chat` on top of every newly pushed screen because pathname is still `/channels/...`.
- The guard catches the taps in `MobileSpacesScreen` and `MobileDmsScreen`, which navigate in place and push the screen themselves.
- The guard also catches going back between two chats: the stack is popped first, and its new top already matches the address.

In-app navigation that lands on a different channel (e.g. tapping a `SpaceInviteCard` Join button while inside another chat) stacks the new `channel-chat` on top so back returns to the originating chat.

### User Profile Mobile Override

`uiStore:openUserProfile` detects `isMobile` and pushes a `user-profile` screen instead of showing a positioned popout. `MobileUserProfileScreen` renders `UserProfileModal` over an empty screen and opens it whenever the screen is on top, so it comes back when a chat started from it is closed. Closing the dialog leaves the screen, and leaving the screen closes the dialog.

---

## MobileScreenStack — Animation State Machine

File: `MobileScreenStack.tsx`

The stack manages CSS slide-in/slide-out animations using a dual-state approach: the canonical `mobileStack` (from uiStore) drives transitions, while `renderStack` (local state) controls what's actually rendered.

### State

```ts
const [transitioning, setTransitioning] = useState<'push' | 'pop' | null>(null);
const [renderStack, setRenderStack] = useState(mobileStack);
const prevStackRef = useRef(mobileStack);
const animatingRef = useRef(false);
```

### Transition Algorithm

The `useEffect` on `mobileStack` compares the new length to the previous length:

**Push (newLen > prevLen):**
1. Set `renderStack = mobileStack` (new screen enters the DOM)
2. Set `transitioning = 'push'` (new screen positioned at `translateX(100%)` — off-screen right)
3. Double `requestAnimationFrame` ensures the off-screen position is painted
4. Set `transitioning = null` (CSS transition kicks in, slides screen to `translateX(0)`)

**Pop (newLen < prevLen):**
1. Set `transitioning = 'pop'` (top screen gets `transition-transform duration-200 ease-out` + `translateX(100%)`)
2. After 200ms timeout: set `renderStack = mobileStack` (removed screen exits DOM), `transitioning = null`

**Same length (replacement):**
- Directly set `renderStack = mobileStack` (no animation)

**Reduced motion** (`prefers-reduced-motion: reduce`): push and pop set `renderStack = mobileStack` at once, with no transition.

### CSS Classes per Screen State

| Condition | Classes | Transform |
|-----------|---------|-----------|
| Top screen, `transitioning === 'push'` | `absolute inset-0 bg-surface-base z-10 flex flex-col overflow-hidden` | `translateX(100%)` |
| Top screen, `transitioning === 'pop'` | `... transition-transform duration-200 ease-out` | `translateX(100%)` |
| Top screen, settled (no transition) | `... transition-transform duration-200 ease-out` | (none, defaults to 0) |
| Non-top screen | `absolute inset-0 bg-surface-base z-10 flex flex-col overflow-hidden` | (none) |

### Root Screen Visibility

The root screen (spaces/dms/you) is always rendered but has `visibility: hidden` when `renderStack.length > 0`. This avoids unmount/remount when returning to root.

### Animation Timing

| Phase | Duration | Mechanism |
|-------|----------|-----------|
| Push: off-screen paint | ~2 frames (via double rAF) | `requestAnimationFrame` x2 |
| Push: slide in | 200ms | CSS `transition-transform duration-200 ease-out` |
| Pop: slide out | 200ms | CSS `transition-transform duration-200 ease-out` |
| Pop: DOM cleanup | 200ms | `setTimeout(200)` after which `renderStack` is updated |

---

## MobileBottomNav — Tab Bar

File: `MobileBottomNav.tsx`

### Visibility

Returns `null` when `mobileStack.length > 0` — hidden whenever a pushed screen is active.

### Tabs

| Tab | Badge Type | Badge Source |
|-----|-----------|--------------|
| Spaces | Dot (red) | `unreadChannels` has any channel that is neither voice nor a DM |
| DMs | Numeric count | Count of `dmChannels` in `unreadChannels` |
| You | Dot (red) | Native incoming friend requests or an instance update badge (`useInstanceUpdateBadge`) |

Badge caps at `99+` for numeric badges.

In the Spaces screen each space icon carries its unread mentions (`SpaceUnreadBadge`), like the desktop sidebar.

### Tab Tap Behavior

| Tab | Navigation |
|-----|------------|
| Spaces | Navigates to `/channels/<currentSpaceId ?? lastSelectedSpaceId>` if either is set, otherwise `/` (which redirects to `/channels/@me`); replaces the history entry |
| DMs | Navigates to `/channels/@me`; replaces the history entry |
| You | No navigation (stays on current route) |

All tabs call `setMobileTab(tab)` which clears the mobile stack.

The Spaces tab prefers `useSpaceStore.getState().currentSpaceId` — the canonical "currently selected space" — and falls back to `lastSelectedSpaceId`, a sticky memory in `useSpaceStore` that survives `@me` navigation. `currentSpaceId` is the canonical answer when available (URL routing, the space strip, SpaceInviteCard joins all set it), but `AppLayout`'s URL effect clears `currentSpaceId` to null whenever the URL is `/channels/@me`. Without the sticky fallback, returning to Spaces after a DMs/Friends/Settings detour would have nothing to anchor to and `MobileSpacesScreen`'s auto-select would fall back to `spaces[0]`. The previous `Object.keys(lastChannelPerSpace)[0]` approach was wrong for a different reason (it returned the first-inserted key, locking the tab to whichever space the user opened first in their session); `lastChannelPerSpace` is still used by `MobileSpacesScreen.setLastChannel` for the per-space last-channel-jump-on-channel-tap feature — that remains a separate concern.

`MobileSpacesScreen` mirrors the same fallback at mount: `useState(currentSpaceId ?? lastSelectedSpaceId)`. After a DM detour the screen remounts with `currentSpaceId === null` (cleared by AppLayout) but the sticky memory still resolves to the previously-selected space. The local `setCurrentSpace(selectedSpaceId)` effect then restores `currentSpaceId` to that value, so the rest of the app sees a consistent selection.

`lastSelectedSpaceId` lifecycle (defined in `useSpaceStore`):

- Updated on every `setCurrentSpace(non-null)` call and when `loadSpaceDetail` succeeds for the space still open.
- NOT cleared by `setCurrentSpace(null)` — that's the whole point.
- Cleared to null only when the remembered space is actually removed: `removeSpace` (a kick or ban over WS, and what `deleteSpace` and `leaveSpace` end in) and `reset` (logout).
- Ephemeral — not persisted to localStorage. On page reload the URL drives initial state; the sticky memory only matters within a session, between tab cycles.

### Styling

- Container: `glass-bubble` surface tier
- Height: `calc(56px + var(--safe-bottom))`
- Active tab: `text-accent-primary`; Inactive: `text-txt-secondary`

---

## Edge Swipe-Back Gesture (`useSwipeGesture`)

File: `hooks/useSwipeGesture.ts`

### Parameters

| Param | Default | Description |
|-------|---------|-------------|
| `onSwipeRight` | — | Callback fired on successful swipe |
| `edgeThreshold` | `20` (px) | Touch must start within this distance from the left edge |
| `swipeThreshold` | `50` (px) | Horizontal movement required to trigger |
| `enabled` | `true` | Disables all event listeners when false |

### Algorithm

1. `touchstart`: If `touch.clientX <= 20`, record start position
2. `touchmove`: If vertical movement exceeds horizontal (and not already swiping), cancel. If horizontal dx > 50px, set swiping flag and `preventDefault()`
3. `touchend` / `touchcancel`: If swiping flag is set, fire `onSwipeRight`

### Usage in MobileShell

```ts
useSwipeGesture({
  onSwipeRight: swipeBackMobile,
  enabled: mobileStack.length > 0,
});
```

Only active when there are pushed screens to pop. Document-level event listeners are added/removed based on `enabled`.

Event options: `touchstart` is `{ passive: true }`, `touchmove` is `{ passive: false }` (allows `preventDefault` to block scroll during swipe).

---

## Screen Map

`MobileShell` exports a `mobileScreenMap` that maps screen keys to render functions:

| Screen Key | Component | Params |
|------------|-----------|--------|
| `channel-chat` | `MobileChatScreen` | `{ channelId, spaceId }` |
| `friends` | `FriendsPage` (with `mobile` prop) | — |
| `bookmarks` | `MobileBookmarksScreen` | — |
| `settings` | `MobileSettingsScreen` | — |
| `settings-account` | `MobileSettingsScreen` | `initialPanel="account"` |
| `settings-appearance` | `MobileSettingsScreen` | `initialPanel="appearance"` |
| `settings-voice` | `MobileSettingsScreen` | `initialPanel="voice"` |
| `settings-notifications` | `MobileSettingsScreen` | `initialPanel="notifications"` (listed outside the Android app) |
| `settings-privacy` | `MobileSettingsScreen` | `initialPanel="privacy"` |
| `settings-stickers` | `MobileSettingsScreen` | `initialPanel="stickers"` |
| `settings-keybinds` | `MobileSettingsScreen` | `initialPanel="keybinds"` (Electron-only entry; map row always present) |
| `settings-android` | `MobileSettingsScreen` | `initialPanel="android"` (listed only inside the Android app, see mobile-native.md) |
| `settings-desktop` | `MobileSettingsScreen` | `initialPanel="desktop"` (reachable everywhere; only the panel body differs by environment) |
| `settings-developer` | `MobileSettingsScreen` | `initialPanel="developer"` |
| `settings-bots` | `MobileSettingsScreen` | `initialPanel="bots"` (listed with developer mode on) |
| `settings-instance` | `MobileInstancePanel` | — |
| `settings-instance-general` | `GeneralPanel` (wrapped) | — |
| `settings-instance-registration` | `RegistrationPanel` (wrapped) | — |
| `settings-instance-streaming` | `StreamingPanel` (wrapped) | — |
| `settings-instance-storage` | `StoragePanel` (wrapped) | — |
| `settings-instance-games` | `GamesPanel` (wrapped) | — |
| `settings-instance-updates` | `UpdatesPanel` (wrapped) | — |
| `settings-instance-users` | `UsersPanel` (wrapped) | — |
| `members` | `MobileMembersScreen` | `{ spaceId? }` |
| `group-dm-info` | `MobileGroupDmInfo` | `{ channelId }` |
| `voice-full` | `MobileVoiceFullScreen` | — |
| `user-profile` | `MobileUserProfileScreen` | `{ userId, spaceId?, memberUserId? }` (see "User Profile Mobile Override") |

Instance settings sub-panels (`settings-instance-*`) are wrapped inline with `MobileScreenHeader` + scrollable container + `bg-surface-base`.

---

## Root Screens

### MobileSpacesScreen

Split-pane layout: 60px `glass-strip` space strip on the left + channel list on the right.

**Space strip features:**
- Home/DMs button at top (navigates to DMs tab)
- Folder-aware layout via `spaceLayout` and `folders` from spaceStore
- Unread pill indicator on left edge (8px dot for unread, 32px bar for selected)
- Context menu: Invite, Notifications, Create Folder, Move to Folder, Remove from Folder, Transfer Ownership, Leave
- Add Space button at bottom (opens bottom sheet: Create, when the account may create spaces / Join by invitation)

**Channel list features:**
- Header: space name, Invite (`CREATE_INVITE`) and Space Settings (`MANAGE_SPACE`) buttons
- Channels grouped by categories (collapsible)
- Uncategorized channels rendered first
- Text channels: `#` prefix, unread dot, selected highlight
- Voice channels: speaker icon, inline `VoiceUserRow` for connected users with context menus
- Voice channel tap opens `MobileVoiceJoinSheet` (not direct join)
- Text channel tap: navigates via router + pushes `channel-chat` screen
- Channel context menu: Notifications (text channels), Settings (`MANAGE_CHANNELS`, or `MANAGE_WEBHOOKS` on a text channel) and Delete (`MANAGE_CHANNELS`). The category menu needs `MANAGE_CHANNELS`
- Muted channels carry `ChannelMutedIndicator`
- **Loading skeleton:** while `useSpaceStore.loadingSpaceId === selectedSpaceId`, the channel-list area renders a shimmer skeleton (uncategorized rows + category header + categorized rows). Gated through `useDelayedLoading` so cached/fast loads don't flash the placeholder. Mirrors desktop `ChannelSidebar`'s `showChannelSkeleton`. Skeleton row geometry matches the real channel rows (`px-3 py-2` with `w-4 h-4` icon → ~36px row).
- **Empty-state mascot — settle gate:** the "No channels yet." mascot must NOT render during the pre-skeleton load window (the < 200 ms threshold of `useDelayedLoading`). Without a settle gate, every space switch flashes the mascot for ~50–200 ms because `state.channels` only ever holds the most-recently loaded space's channels — `spaceChannels` filters to `[]` immediately on selection change while `loadSpaceDetail` is still in flight. The mascot is gated on `isSpaceSettledEmpty = !isLoadingSelectedSpace && loadedSpaceIds.has(selectedSpaceId) && spaceChannels.length === 0`. `loadedSpaceIds` is a `Set<string>` on `useSpaceStore`, populated only on successful `loadSpaceDetail` completion (not on failed loads), and pruned by `removeSpace` (which `deleteSpace` and `leaveSpace` end in) and `reset`. Render order is therefore: skeleton (loading, > threshold) → blank (loading, < threshold) → mascot (settled empty) → real channel list. Desktop `ChannelSidebar` has no empty-state branch, so this asymmetry is mobile-only.

**Layout resolution** (`resolveSpaceLayout` in `utils/spaceLayout.ts`):
- `spaceLayout` array items can be `{ t: 's', id }` (space) or `{ t: 'f', id }` (folder)
- Spaces not in the layout are appended at the end
- Folder items render as folder icon buttons that open `MobileFolderSheet`

### MobileDmsScreen

- Header: "Messages" title + "Friends" button
- Online friends activity row (horizontal scroll, shows avatar + status dot)
- DM list sorted by last message time (newest first)
- Each DM row: avatar, name, message preview, timestamp, unread dot
- Group DMs: rendered via the shared `<AvatarStack>` (size 40, `border="chat"`, `iconUrl={dm.icon}`) so single-other-member groups, 2-member overlap, and 3+ grids match the desktop sidebar; group name comes from `formatDmHeaderName`. Context menu: "Leave Group".
- Native account names are shown exactly; `@` in a retained username is not remote identity metadata.
- Empty state: sleeping mascot
- FAB: New DM button (opens `newDm` modal), positioned `bottom-20 right-4`

### MobileYouScreen

- Settings gear in header (pushes `settings`)
- Profile card: banner/accent background, avatar (-10 overlap), display name, username, custom status, bio
- Action rows (each pushes a screen): Edit Profile, Friends, Bookmarks, Voice & Video.
- Log Out button with `ConfirmDialog`

---

## Pushed Screen Components

### MobileChatScreen

Params: `{ channelId, spaceId }`

- Loads messages and sets current channel on mount via `useChatStore`
- Resolves channel name: DM names from member list (group: comma-separated), space channels by `#name`
- Custom header with back button + channel name + pins button (`PinsButton`, the desktop header's; the panel spans the screen width below it) + `TransferIndicator` + DM call button (DMs only) + members/group-info button
- DM call button shows for 1-on-1 and group DMs, and is hidden for space channels and deleted-partner DMs (they are read-only). It is a 44px tap target that draws a 32px round chip, so it keeps the header's icon rhythm. Its states, first match wins:

  | State | When | Looks | Tap |
  |-------|------|-------|-----|
  | In call | `activeDmCall` is this DM | `bg-accent-mint/20 text-accent-mint` chip, upright phone | pushes `voice-full` (as the voice mini bar does) |
  | Ringing | `outgoingCall` is this DM | `bg-accent-rose/20 text-accent-rose` chip (the mini bar's hang-up), phone turned 135° | `cancelOutgoingDmCall` |
  | Join | the DM's call is running (`isDmCallRunning`) and `canStartDmCall` allows | bare `text-accent-mint` phone, no chip | `joinDmCall` |
  | Idle | `canStartDmCall` allows | bare `text-txt-secondary` phone, no chip | `startDmCall` |
  | Busy | otherwise (a call rings in either direction or runs in another DM) | bare `text-txt-tertiary/60` phone, disabled | none |

  `canStartDmCall`, `isDmCallRunning`, `startDmCall`, `joinDmCall` and `cancelOutgoingDmCall` live in `utils/voiceActions.ts` and are the same functions the desktop DM header calls, so the two headers cannot disagree about when a call may start or where the start and cancel are sent.
- Members button shows for space channels AND group DMs; hidden for 1-on-1 DMs (no roster). Space channels push the `members` screen; group DMs push the `group-dm-info` screen so the user lands on the full info + management surface (`MobileGroupDmInfo`).
- Renders `MessageList` and `MessageInput` (which holds the `TypingIndicator`), or `DmDeletedNotice` in place of the composer when the DM partner is deleted

### MobileSettingsScreen

Two modes controlled by `initialPanel` prop:

1. **Hub mode** (`initialPanel` undefined): Account, Appearance, Voice & Video, Notifications (outside the Android app), Privacy, Stickers, Keybinds (Electron), Desktop, Android (inside the Android app), Developer, Bots (developer mode on) and Instance (admins, with the update dot); each pushes `settings-{id}`.
2. **Direct panel mode** (`initialPanel` set): the selected native panel with a back header.

**Desktop entry.** The Desktop section is listed everywhere, mirroring the `UserSettings` modal's wiring: inside Electron it opens `DesktopPanel`, in a browser it opens `DesktopDownloadPanel`, the download offer (see `docs/systems/desktop.md`, "Desktop tab in the browser"). A phone is a reasonable place to be offered the desktop build, because the visitor may be downloading for another machine. The download panel needs the instance version, so the screen fetches `api.instance.info()` on mount when that panel is the one being opened, cancelled on unmount; a failed fetch is tolerated and every link falls back to the releases listing.

**Keybinds stays Electron-only.** It appears in the hub list only when `isElectron() === true`. `KeybindsPanel`'s value comes from the desktop app's `uiohook-napi`-backed global keybind manager. The web fallback (only-when-tab-focused, no global hooks, no recording flow on touch keyboards) has no useful surface for a phone-shaped viewport. Showing the panel anyway would mislead a mobile-web user into recording a binding that can never fire.

Both panels are mobile-fit at 360-390px viewports (single-column rows with `flex justify-between`, `min-w-0` on labels, small tap-target buttons). The gate is therefore a list-visibility decision, not a layout decision: once a desktop user happens to be on a narrow viewport (split-window, dock, etc.), the panels render correctly.

### MobileInstancePanel

Admin hub for General, Registration, Streaming, Storage, Games, Updates and Users,
matching desktop. It prefetches native instance settings; Streaming owns its own
policy fetch. Updates carries the update dot.

`MobileSettingsScreen` lists the Instance entry for admins only; the server authorizes every request of these panels.

### MobileMembersScreen

Params: `{ spaceId? }` (falls back to `currentSpaceId`)

- Lists the members who can see the focused channel (`useChannelMemberList`), with their count in the title
- Groups online members by their highest-positioned role shown separately
- Owner gets the `__owner__` group when the space shows its owner separately (`ownerDisplay.hoisted`), headed by `OwnerTitleHeading` as on desktop: the owner title when one is set, with the owner's edit control (spaces.md, "Owner title")
- Offline members in separate section
- Each member row: avatar with status, role-colored native name, activity card
- Tap opens `user-profile` screen

Member group resolution (`groupMembers` in `utils/memberGroups.ts`, shared with desktop):
1. Owner, when hoisted: `__owner__`
2. Otherwise the highest role whose `hoisted` is not `false`
3. Otherwise `__online__`

**Loading skeleton:** while the channel's viewers are pending or `useSpaceStore.loadingSpaceId === spaceId` (the same flag that gates `MobileSpacesScreen`'s channel-list skeleton — `loadSpaceDetail` populates members alongside channels), the screen renders a shimmer skeleton (two role-section headers + circular avatar placeholders + name bars). Gated through `useDelayedLoading` so cached/fast loads don't flash the placeholder. Mirrors desktop `MemberSidebar`'s `showMemberSkeleton`. Skeleton rows are as tall as the member rows (`gap-2.5 py-2.5` with a 36px avatar → ~52px row).

### MobileGroupDmInfo

Params: `{ channelId }`

Pushed by `MobileChatScreen`'s members button when the active channel is a group DM. Mirrors `MobileMembersScreen`'s scroll-body geometry and condenses the desktop `GroupDmSettings` modal + `DmRosterPanel` into a single column.

Layout:
- Header (`MobileScreenHeader`): "Group Info" + back button.
- Hero: `<AvatarStack size=80 border="chat" iconUrl={dm.icon}>` (or icon when set), large group name (`dm.name ?? comma-joined fallback`), `N members`, and an Edit button (owner-only) that toggles **inline edit mode** — name becomes a text input; tapping the icon opens the existing `ImageCropModal` (also used by `RegisterPage` and `CreateSpace`). Cancel also shows in the header. A Save/Cancel bar appears at the bottom of the screen, positioned via `useVisualViewportInset` so it rides above the iOS keyboard. Upload defers to Save (no orphan uploads).
- Actions row: Add Member (any member; opens `AddDmMemberModal`; disabled at `MAX_GROUP_MEMBERS`).
- Members list: OWNER (crown badge), ONLINE, OFFLINE (dimmed). Uses the shared `DmMemberRow` component. Tap → `user-profile` screen. Long-press OR always-visible kebab → context menu (`Transfer Ownership` and `Remove from Group` are owner-only and hidden on self; `Remove Friend` shown when row user is a friend AND not self). Self/owner comparisons use native account IDs.
- Destructive footer: "Leave Group" (red).

Owner-only API calls (`updateMetadata`, `kickMember`, `transferOwnership`) use the primary API, native DM ID and the authenticated owner check. See [dm-system.md](dm-system.md).

### MobileScreenHeader

Reusable header component used by `MobileInstancePanel`, `MobileMembersScreen`, `MobileSettingsScreen`, `MobileGroupDmInfo`, `MobileBookmarksScreen`, and inline in screen map wrappers.

```ts
interface MobileScreenHeaderProps {
  title: string;
  rightActions?: React.ReactNode;
}
```

- Height: 48px (`h-12`)
- Back button calls `goBackMobile()`
- Bottom border: `border-border-soft`
- Background: `bg-surface-base`

**Canonical pattern — TransferIndicator in `rightActions`:** every settings/instance screen mounts `<TransferIndicator />` via the `rightActions` slot so an in-flight profile/banner upload (or any transfer initiated before navigating into settings) remains visible and controllable from the screen the user is currently on. Wired in: `MobileSettingsScreen` (hub + each direct panel mode), `MobileInstancePanel`, and the seven `settings-instance-*` wrappers in `MobileShell.tsx` (general / registration / streaming / storage / games / updates / users). The indicator is idle-cheap — a single Map subscription + small icon button when no transfers are active — so mounting it on every settings screen has no measurable performance cost. See `docs/systems/uploads.md` for the transfer-chrome surface inventory.

`MobileChatScreen` uses its own inline header (not `MobileScreenHeader`) and mounts `TransferIndicator` directly. On mobile the dropdown panel is `fixed right-2 top-14` (desktop: `absolute right-0 top-full mt-2`) and its width is `min(300px, calc(100 * var(--app-vw) - 16px))` to avoid clipping on narrow viewports. Click-outside dismissal listens to both `mousedown` and `touchstart` so iOS Safari closes the tray on a single tap.

---

## Voice Overlay

**Mobile is the sole owner of voice overlay chrome.** `<PictureInPicture />` is a desktop-only component; `AppLayout`'s mobile branch does NOT mount it. The mobile equivalents are `MobileVoiceMiniBar` (always-visible call-active overlay between the screen stack and bottom nav) and `MobileVoiceFullScreen` (pushed-screen full takeover). Mounting PiP on mobile would render its 320×180 floating box on top of the mobile shell whenever `currentVoiceChannelId` was set but `voice-full` was not on the stack.

### Voice Join Flow (Mobile)

`MobileSpacesScreen.handleVoiceJoin` is the single entry point on mobile:

1. Apply pre-mute if requested (`voiceStore.setMuted(true)`).
2. Call `joinVoiceChannel(channelId, connectFn)` (which sends `voice_join` WS, gets a LiveKit token, and connects the room).
3. Close the join sheet (`setVoiceJoinChannelId(null)`).
4. `pushMobileScreen('voice-full')` — must match the key in `mobileScreenMap`: an unknown key renders nothing over a hidden root screen.

The user lands directly in `MobileVoiceFullScreen` — there is no intermediate "connecting" screen. While LiveKit handshakes, the participant grid renders with whatever `voiceStore.voiceUsers` already contains (typically just the local user) and updates as remote participants arrive.

### MobileVoiceMiniBar

File: `MobileVoiceMiniBar.tsx`

**Visibility rules:**
- Shown when `currentVoiceChannelId` or `activeDmCall` is set
- Hidden when `voice-full` is the top screen in `mobileStack`

**Layout:** `glass-bubble` container, `mx-2 mb-1 rounded-2xl`. Positioned between `MobileScreenStack` and `MobileBottomNav` in the DOM.

**Content:**
- Left: circle icon (mint; amber while reconnecting; rose once dropped) + channel or DM name + participant count (tap expands to `voice-full`)
- Right: mute toggle, deafen toggle, disconnect button; Retry (`reconnectVoice`) once the connection dropped
- Quick controls use `e.stopPropagation()` to prevent expanding on control taps

**Actions:** `toggleMuteFromControl`, `toggleDeafenFromControl` and `handleDisconnectAction` from `utils/voiceActions`, as on desktop. `handleDisconnectAction` ends a DM call or leaves a space voice channel.

### MobileVoiceFullScreen

File: `MobileVoiceFullScreen.tsx`

**Header:** Collapse chevron (down arrow, `goBackMobile`), channel name, space name subtitle, participant count, `VideoOnlyToggle`, connection info button, members button (space channels only).

**Microphone banner.** While `micPermissionDenied` is set, a banner under the header offers "Allow microphone", which calls `requestMicPermission` from the tap.

**Participant grid:** **Renders `<VoiceGrid>` from `packages/web/src/components/voice/VoiceGrid.tsx` — the same component desktop uses.** This is the source of the camera + screen-share rendering pipeline; mobile has no separate tile components. Reusing `VoiceGrid` gives mobile feature parity with desktop for free:

- Camera tracks (`p.videoTrack` from `ParticipantInfo`) attach to a `<video>` element via LiveKit's `Track.attach(el)` so the SFU adaptive-stream observer can downshift simulcast layers based on the tile's painted pixel size — automatically scaling quality down on phone-shaped tiles.
- Local camera: the local participant's `videoTrack` is attached identically, with `muted` on the `<video>` element so the user's own camera doesn't echo through their speakers. (`VoiceUser` sets `muted={isLocal}`.)
- Remote screen-share tracks render in a `StreamTile`: one extra tile per streaming participant whose camera is on, or the participant's only tile (in place of their own) when the camera is off (see `docs/systems/voice.md` → "Voice Grid Tiles") — the user must tap "Watch Stream" or focus the tile to subscribe; until then it's an avatar placeholder. `setStreamSubscription` and the `stream_watch` data-channel protocol fire identically on mobile.
- Always the plain grid: the desktop call layouts and tile drag and drop (see `voice.md` → "Call Layouts and Tile Arrangement") need `arrangeable`, which this screen does not pass.
- Tap-to-focus: tapping any tile sets `voiceStore.focusedParticipantId` and the grid switches into the focused-publisher layout (one large tile + bottom strip of others). This works through touch events without modification.
- Mute / deafen / camera badges, speaking-ring, "(you)" suffix, context-menu (right-click on desktop, long-press on iOS — Safari fires `contextmenu` on long-press), local-mute/volume sliders, watch/unwatch — all carry over.
- The call header's video-only toggle uses the same persisted local preference as desktop. It affects only the grid and focused strip; the connected count and call controls are unchanged.

**A game with the whole screen.** A game may ask for it ([games-platform.md](games-platform.md#45-screen)). `GameSession` then draws the game over this screen, with `GameImmersiveControls` on top (microphone, call controls, leave the room). The call controls button brings this screen back, and its header then has a button that returns the game to full screen. Leaving the screen, also with Back, ends it.

**Auto-focus on screen-share (mobile-only).** When `MobileVoiceFullScreen` mounts (or while it's already mounted) and another participant's screen share appears, the screen sets `focusedParticipantId` to the first live `${identity}:stream` tile, unless a joined game is focused, so the user lands directly on the watchable stream. Two refs gate the behaviour:

- `userTouchedFocusRef` — flips `true` the first time `focusedParticipantId` changes to anything other than the auto-focused key, or to `null` after auto-focus had been set. Once flipped it stays flipped for the screen lifetime; auto-focus bails out. This means a user who explicitly dismisses focus via the Grid button never has it forced back on, even if a new screen-share starts.
- `lastAutoFocusedKeyRef` — records the key we last auto-focused so the user-interaction detection can distinguish "user picked a different tile" from "we just set it ourselves".

The unmount cleanup clears `focusedParticipantId` so re-entering the call screen is a clean slate. Desktop is unaffected — auto-focus lives in `MobileVoiceFullScreen`, not `VoiceGrid`.

**Control bar:** `glass-bubble` container with safe area margin. Up to seven round buttons.

| Button | Action | State Colors |
|--------|--------|-------------|
| Mute | `toggleMuteFromControl` (from `utils/voiceActions`); disabled in the AFK channel | Active: `bg-accent-rose/20 text-accent-rose`, Inactive: `bg-surface-elevated text-txt-primary` |
| Deafen | `toggleDeafenFromControl` | Same as mute |
| Camera | `handleCameraAction` (canonical, from `utils/voiceActions`) | Active: `bg-accent-mint/20 text-accent-mint`, Inactive: same |
| Screen share | `handleScreenShareAction` (canonical, from `utils/voiceActions`) | Same as camera |
| Soundboard | `SoundboardButton`, space voice channels only; opens the compact panel as a sheet (soundboard.md) | — |
| Games | `GamesButton`, see "Games in calls" | Mint dot while rooms are active |
| Disconnect | `handleDisconnectAction` + `goBackMobile` | Always `bg-accent-rose text-white` |

**Screen-share button wiring (load-bearing).** The button calls `handleScreenShareAction`, **not** `voiceStore.toggleScreenShare`. The store action only flips the boolean — it never calls `getDisplayMedia` or publishes a track. `handleScreenShareAction` is the canonical path (also used by `VoiceControlBar` and the keybind handler): idle it opens `ScreenShareSetup`, which on a phone is `ScreenShareSheet` (one start button; the system asks what to share), live it calls `stopScreenShare(room)`. Where `isScreenCaptureSupported()` is false (a phone browser without `getDisplayMedia`, or an Android app without the capture bridge) the sheet says so instead of starting.

**In-call camera switcher (mobile-only).** While the camera is on and more than one `videoinput` exists, a labelled "Switch camera" pill sits in its own row above the control bar, or beside it in landscape. One tap moves between the front and the rear camera (`useCameraSwitch`); outside phones it goes to the next device. The list is read again once a camera is open, since it is incomplete before the grant. See [voice.md](voice.md), "Front and rear camera".

**Own share in the Android app.** The local `StreamTile` shows "You are sharing your screen" and a Stop button instead of the picture: the phone's screen would show itself, endlessly.

**Voice tile text-selection suppression.** `VoiceUser` and `StreamTile` outer containers carry `data-context-menu` attribute. The global `html[data-viewport="mobile"]` rule in `globals.css` applies `user-select: none` (and inheriting `-webkit-touch-callout: none` via the `*` rule) to every `[data-context-menu]` element, which also inherits to children. Without this, iOS Safari's long-press handler synthesizes the context menu correctly via `useGlobalLongPress`, but the OS *also* triggers native text selection during the 500 ms hold, leaving the entire page's text highlighted in the background after the menu opens. The `data-context-menu` opt-in is the established convention used by `Message.tsx`, `MobileDmsScreen.tsx`, `MobileFolderSheet.tsx`, and `MobileSpacesScreen.tsx`.

**Guard:** With neither a voice channel nor a DM call it renders null and, when it is the top screen, calls `goBackMobile()`.

**Layout sizing.** The grid body is `flex-1` between the 48 px header and the floating control bar; on a 390 × 844 viewport the body is roughly 390 × 720, so:

- **1 participant:** the lone tile fills the body minus padding (~366 × 206 at 16 : 9). Just the local user's avatar / camera with the standard speaking-ring + name overlay.
- **2 participants:** `useGridLayout` picks the configuration that maximises tile area. On a portrait phone that's `cols=1, rows=2` — two stacked 16 : 9 tiles ~366 × 200 each, vertically centred.
- **3–4 participants:** typically `cols=2, rows=2` (4) or `cols=1, rows=3` (3). The same area-maximising algorithm runs on mobile and desktop; nothing is mobile-specific.
- **Focused mode:** the focused tile fills the body minus the 120 px (max 20 vh) bottom strip; the strip horizontally scrolls if other-participant count exceeds the visible width.

No mobile-specific min-tile clamp exists. If the area-maximising solver picks an absurdly small tile for many participants, paginate-or-scroll is intentionally not added — the issue is symmetric with desktop and any future mobile-only paginator should land on desktop too.

---

## MobileFolderSheet

File: `MobileFolderSheet.tsx`

Bottom sheet for viewing and managing space folders.

**Presentation:**
- Fixed overlay: `z-[300]` backdrop + `z-[301]` sheet
- Glass: `glass-modal` surface tier
- Animation: `animate-slide-up-sheet` (200ms ease-out translateY)
- Max height: `calc(60 * var(--app-vh))`
- Drag handle: `w-10 h-1` rounded pill

**Props:**

```ts
interface MobileFolderSheetProps {
  folder: SpaceFolder;
  onClose: () => void;
  onSelectSpace: (spaceId: string) => void;
  onUpdateFolder: (folderId: string, updates: { name?: string | null; color?: string | null }) => void;
  onUngroup: (folderId: string) => void;
}
```

**Features:**
- Folder header with color swatch, name (inline editable), space count
- Context menu: Rename, Color picker (7 accent colors + clear), Ungroup (danger)
- Space list with gradient/icon thumbnails, tap selects space and closes sheet

**Folder colors:**

| Name | Value |
|------|-------|
| Mint | `rgb(var(--accent-mint))` |
| Peach | `rgb(var(--accent-peach))` |
| Lavender | `rgb(var(--accent-lavender))` |
| Sky | `rgb(var(--accent-sky))` |
| Amber | `rgb(var(--accent-amber))` |
| Rose | `rgb(var(--accent-rose))` |
| Coral | `rgb(var(--accent-coral))` |

---

## Safe Area Handling

Several mobile components respect the iOS safe area inset:

| Component | CSS |
|-----------|-----|
| MobileBottomNav | `paddingBottom: var(--safe-bottom)`, height includes inset |
| MobileVoiceFullScreen control bar | `marginBottom: calc(0.5rem + var(--safe-bottom))` |
| MobileFolderSheet | `paddingBottom: var(--safe-bottom)` |
| MobileSpacesScreen add sheet | `paddingBottom: var(--safe-bottom)` |
| MobileShell | `paddingTop: var(--safe-top)` |
| MessageInput | `bottom: calc(var(--safe-bottom) + 6px)` (keyboard closed) / `0px` (keyboard open) / `4px` (text focused in an iOS PWA) — see "Floating Composer" below |

The root `MobileShell` normally uses `height: calc(100 * var(--app-dvh))` (dynamic viewport height, scale-adjusted) to account for mobile browser chrome, and `100%` in an installed PWA (`isStandalonePwa()`). **When the iOS soft keyboard is open** (detected via `useVisualViewportInset().keyboardOpen`), the shell switches to the visual viewport's height (in layout pixels) so the visible region of the shell is exactly the area above the keyboard. This is the load-bearing mechanism for the floating composer landing flush against the keyboard top — see "Floating Composer" below.

---

## Floating Composer (Chat MessageInput)

The chat composer (`MessageInput.tsx`) is a `glass-bubble` floating overlay on **both** desktop and mobile — there is no flow-positioned mobile branch. The pattern is shared so feature parity is automatic.

### Layout model

```
┌──────────────────────────────────────────────┐
│  MobileChatScreen / MainContent              │  ← `relative flex flex-col`
│  ┌────────────────────────────────────────┐  │
│  │ <MessageList />                        │  │  ← fills the chat region
│  │   (scrolls; content's `paddingBottom`  │  │
│  │   = `var(--composer-clearance, 80px)`  │  │
│  │   so the last message always clears    │  │
│  │   the bubble with a 12px breathing gap)│  │
│  └────────────────────────────────────────┘  │
│  ┌────────────────────────────────────────┐  │
│  │ <MessageInput />                       │  │  ← `position: absolute`
│  │  glass-bubble, translucent             │  │     `left-2 right-2 z-[110]`
│  │  bottom = 0 (kbd open) / safe+6 (kbd   │  │     (mobile) / `desktop:left-3 desktop:right-3 desktop:bottom-3`
│  │  closed). Writes --composer-clearance  │  │
│  │  on its parent via ResizeObserver.     │  │
│  └────────────────────────────────────────┘  │
└──────────────────────────────────────────────┘
```

The MessageList scroll region fills the entire chat area. The composer is `position: absolute` and overlays the bottom; messages scroll *behind* the translucent bubble. **Containers must declare `position: relative`** for the composer's absolute positioning to resolve correctly — `MainContent` does this on its outermost flex column; `MobileChatScreen` does this on the inner messages-and-composer wrapper.

### Last-message clearance — the `--composer-clearance` CSS variable

The MessageList content's `paddingBottom` is **dynamic**, driven by a CSS variable named `--composer-clearance` written to the chat region's wrapper element by `MessageInput` via a `ResizeObserver`:

```
--composer-clearance = composer.height + composer.bottom-offset + 12 px
```

Where `bottom-offset` is the gap between the wrapper's bottom edge and the composer's bottom edge (i.e. the resolved value of the composer's `bottom` style — `12 px` on desktop, `var(--safe-bottom) + 6` ≈ `40 px` on iPhone with keyboard closed, `0` on mobile with keyboard open, `4 px` in an iOS PWA with the composer focused). The `+12 px` constant is the desired breathing-room gap between the last message's bottom edge and the composer's top edge.

`MessageList` reads `var(--composer-clearance, 80px)` as `paddingBottom`. The `80px` fallback covers the brief mount window before the first measurement, plus any future surface that mounts a `MessageList` without a sibling `MessageInput`.

**How the composer keeps it.** `MessageInput.syncClearance` measures the bubble and its parent and writes the variable only when the value changed. Three layout effects call it:

- One keyed on the composer element (`composerEl`) measures once, then observes the composer and its parent with a `ResizeObserver` and listens to `visualViewport` `resize` and `scroll`. When the composer moves to another region it removes the variable from the old one; the permission-denied bubble and the full composer swapping in the same region do not remove it.
- One keyed on what moves or fills the composer without necessarily resizing it or its parent (`isMobile`, `keyboardOpen`, `textInputFocused`, the reply target, the staged-file count) re-measures and leaves the observers alone.
- One removes the variable when the composer unmounts.

The variable is never removed and set again while the composer is mounted. The message list holds its view against it, and a removal, even one undone in the same task, lets the browser lay the list out at the 80 px fallback and clamp its scroll offset, which leaves the newest messages under the composer (issue #361; message-list.md "Bottom clearance").

**Why dynamic?** The previous static `pb-20` (80 px) was sized for the desktop case (composer ≈ 50 px tall + 12 px bottom = 62 px, leaving 18 px of gap). On iPhone with the keyboard closed, the composer's bottom-offset is `var(--safe-bottom) + 6` ≈ 40 px, so `composer-height + bottom-offset` ≈ `44 + 40` = `84 px` — already exceeding the 80 px `pb-20`, with **negative** breathing room. The composer also grows when the user replies to a message (banner adds 36 px) or stages attachments (tile row adds 184 px), so any static value is wrong for some configurations. The ResizeObserver-driven CSS variable is the only correct model.

The variable is scoped to the chat region's wrapper rather than `:root` so future multi-pane layouts (e.g. side-by-side DM list + chat, voice chat side-panel) don't cross-talk; a wrapper-scoped variable inherits naturally to its `MessageList` descendant.

### `useVisualViewportInset()` — keyboard-aware geometry

iOS Safari's `env(safe-area-inset-bottom)` is defined relative to the **layout** viewport (full screen), not the **visual** viewport (the visible region above the soft keyboard). When the iOS soft keyboard slides up, the layout viewport stays the same height and `safe-area-inset-bottom` still reports ~34 px (the home-indicator inset). A composer pinned to `bottom: var(--safe-bottom) + 6 px` (which wraps that same `env()` value, divided by the interface scale) therefore ends up `~40 px` above the layout-bottom, which on iPhone 14 Pro is `300+ px` above the keyboard — there is a huge empty gap between the composer and the keyboard top.

The hook subscribes to `window.visualViewport.resize` / `scroll` and computes:

```
keyboardOcclusion = window.innerHeight - (visualViewport.offsetTop + visualViewport.height)
```

It returns `{ value, keyboardOpen, textInputFocused, height, offsetTop }`, lengths in layout pixels:
- `value` — `'<n>px'` when the keyboard is open (the occlusion), or the literal `'var(--safe-bottom)'` string when it is not. Provided for legacy / fallback use.
- `keyboardOpen` — `true` when `keyboardOcclusion > 1`.
- `textInputFocused` — `true` while a text-entry element holds focus. Required for iOS PWA standalone where iOS itself shrinks the layout viewport for the keyboard, so `vv.height === innerHeight` and `keyboardOpen` stays `false` even though the keyboard IS up. Consumers OR `keyboardOpen || textInputFocused` to detect "keyboard probably open". The state-equality check inside the hook MUST include this field : without it, focus changes on an iOS PWA are dropped, and neither the composer's `bottom` nor its clearance (see "How the composer keeps it") follows the keyboard.
- `height` — live `visualViewport.height` (or `null` if `visualViewport` is unavailable).
- `offsetTop` — live `visualViewport.offsetTop`.

#### iOS PWA standalone — the load-bearing mechanism

`MobileShell` consumes `{ keyboardOpen, height }` and sets its own `style.height` to that height whenever the keyboard is open. The chat region's `bottom` edge is therefore exactly the keyboard's top edge, and `<MessageInput style={{ bottom: 0 }}>` lands flush. **This is the primary mechanism, not the inset arithmetic** — sizing the container is far more robust than arithmetic on a `bottom` value, because the math depends on `vv.resize` events firing reliably (which they do not in iOS standalone PWA on several iOS versions). The composer's `bottom` is `0` when the keyboard is open, `4px` when only `textInputFocused` is set (iOS has already shrunk the layout viewport), `var(--safe-bottom) + 6 px` when closed.

To cover the case where `vv.resize` fails to fire on iOS PWA (a long-standing standalone-mode bug), the hook **also** listens to `focusin` / `focusout` on `window` for any text-entry element and **polls** `vv.height` at 32 ms intervals for up to 600 ms after the focus change. Polling exits early once the height is unchanged for three consecutive ticks. This catches the case where iOS silently updates `vv.height` without dispatching a `resize` event — the polling just re-reads the value and re-derives `keyboardOpen`, which then triggers the shell-height update.

When the keyboard is closed, `MobileShell` reverts to its normal height so the shell again extends through the home-indicator safe area, and the composer reverts to `bottom: var(--safe-bottom) + 6 px` so it sits 6 px above the home indicator.

#### Viewport meta hint

`packages/web/index.html`'s viewport `<meta>` includes `interactive-widget=resizes-content`. Chrome (Android) honors this by resizing the layout viewport when the soft keyboard opens, which is the cleaner native equivalent of what `MobileShell` does manually. Safari iOS does not honor it, but it's harmless there.

### MessageInput's mobile vs. desktop class split

The component declares one `composerClass` shared by both modes. Differences:

- Mobile inline `style={{ bottom: keyboardOpen ? '0px' : textInputFocused ? '4px' : 'calc(var(--safe-bottom) + 6px)' }}` — applied only when `useUIStore.isMobile === true`. The hook is safe to call on desktop (no-ops), but the `style` is only emitted on mobile so desktop's CSS-driven `desktop:bottom-3` (12 px) constant is unaffected by the inline override.
- Tailwind: `absolute left-2 right-2 z-[110] glass-bubble rounded-[14px] desktop:left-3 desktop:right-3 desktop:bottom-3`. The `left-2/right-2` 8 px inset is mobile; `desktop:left-3/right-3/bottom-3` overrides to 12 px on desktop. `bottom` is intentionally NOT in the Tailwind class on mobile — the inline `style.bottom` provides the dynamic value.

`TypingIndicator` is rendered inside `MessageInput` (anchored `absolute bottom-full` to the bubble) so it appears just above the composer. Mobile chat screens must NOT render an additional `TypingIndicator` themselves.

#### Focus

Opening a channel or finishing an edit focuses the composer on desktop only. On mobile it would raise the keyboard over the conversation; the user taps the composer to write.

#### Composer-element ref shape

`MessageInput` tracks the live composer DOM element via a callback ref that fans out to (a) the existing imperative `popoverAnchorRef` (consumed by `InputPopover` for anchor positioning; the mention picker anchors elsewhere, see "Mention display") AND (b) a state-backed `composerEl` slot that the clearance effects are keyed on (see "How the composer keeps it"). The state-backed slot is required because the component renders different JSX when `canSendMessages` is false (the no-permission early-return path) vs. true (the full composer): an effect keyed only on stable deps would not re-run when the ref attaches as the JSX flips, so the observers would stay on the old element. Channel permissions arrive asynchronously, so the initial mount renders the no-permission JSX first and re-renders the full composer once permissions resolve; the callback ref's `setComposerEl` call re-runs the observer effect at that moment, on the same region, without removing the variable.

### Mention display

The draft keeps the wire format: a mention is a `<@id>` token (`<@&id>` for a role), and that is what `composerStore` saves per channel, what is sent and what counts against `MAX_MESSAGE_LENGTH`. The textarea shows each token whose id the channel knows as `@name`, and paints `@everyone` and `@here`. `MentionTextarea.tsx` paints the text in a mirror behind a native textarea whose own text is transparent, so composition, selection, paste and the placeholder stay native. `composerMentions.ts` maps offsets between the shown text and the draft; `useMentionComposer.ts` holds the picker state and turns each textarea change into a draft edit.

- **Tokens.** The draft is cut by the shared scan in `utils/mentionTokens.ts`, the same one the rendered message, the reply preview and the alert rule use, so a token inside code stays text. Direct mentions use `<@id>` with native account IDs. See [dm-system.md](dm-system.md) for native DM mentions and [permissions.md](permissions.md) for space role/mass-mention authorization.
- **Names.** A token is named through `useChannelUserResolver` (`utils/channelUser.ts`), which reads the same roster and user view as `useChannelUser`, the lookup `MentionBadge` uses, so the composer names a token as the sent message will. A DM's tokens use native account IDs, the signed-in user included. A role token takes its name from the channel's space. An id the channel does not know is shown as written.
- **Edits.** An edit or selection that touches a shown mention replaces the whole token, so no partial id is left behind. The caret is put back only when a whole token went, and never during an IME composition. Typed or pasted `@name` text stays text; the picker inserts the token. A `<@id>` typed or pasted as written is a token like any other.
- **IME.** Enter during an IME composition neither sends nor picks a suggestion (`handleKeyDown` returns first).
- **Picker anchor.** The desktop picker (`MentionPopover.tsx`) is anchored at the typed `@`, a zero-width marker the mirror renders there, and re-measures it after every render (`useFloatingPosition`'s `followAnchor`), since text before the `@` moves it without resizing anything.

Editing a sent message uses its own textarea in `Message.tsx`, which still shows the raw tokens.

---

## Bottom-Sheet Drag-to-Close (`useDragToClose`)

File: `packages/web/src/hooks/useDragToClose.ts`

Four hand-rolled bottom sheets share this gesture hook so each surface gets identical iOS-native-feeling dismissal without depending on a third-party gesture library:

| Sheet | File | Drag-handle area |
|---|---|---|
| Picker sheet: the composer's emoji / GIF / sticker picker (`InputPopover.tsx`) and the reaction picker the message menu's "+" opens (`Message.tsx`) | `packages/web/src/components/chat/MobilePickerSheet.tsx` | Visible pill + the caller's header (the composer's tab bar; none for reactions) |
| Voice-channel join sheet | `packages/web/src/components/voice/MobileVoiceJoinSheet.tsx` | Visible pill + title row |
| Space-folder sheet | `packages/web/src/components/layout/MobileFolderSheet.tsx` | Visible pill + folder header row |
| Screen-share start sheet | `packages/web/src/components/voice/ScreenShareSheet.tsx` | Visible pill + title |

### Hook contract

```ts
const { sheetStyle, handleProps, isDragging, isClosing, hasInteracted } = useDragToClose({
  onClose,                  // required
  closeThreshold = 100,     // px below resting → commits to close on release
  velocityThreshold = 0.5,  // px/ms downward → commits to close on release
  closeAnimationMs = 200,   // close-out transition duration (matches the open keyframe)
  enabled = true,
});
```

- `sheetStyle` — spread onto the sheet container's inline `style`. While dragging, applies `transform: translateY(<dy>px)` with `transition: none` so the sheet follows the finger 1:1. On release, `transition: transform <closeAnimationMs>ms cubic-bezier(0.22, 1, 0.36, 1)` engages and the inline `transform` glides smoothly. If the close gate is met, `dragOffset` is **animated from the current offset directly to viewport height** (no intermediate snap-back to 0), and `onClose` fires after the animation completes.
- `handleProps` — `{ onTouchStart }`. Spread onto the **drag-handle area** (the visible pill + the sheet's header row, never the scrollable content). Scrollable regions and tappable buttons inside the body are unaffected because the document-level `touchmove` / `touchend` listeners are only installed once a drag is in flight.
- `isDragging` — true between `touchstart` and `touchend`.
- `isClosing` — true during the close-out animation phase (after the threshold/velocity gate fires, until `onClose` fires).
- `hasInteracted` — flips `true` on the first touchstart and stays `true` for the lifetime of the consumer mount. **Consumers MUST gate their open-animation classes on `!hasInteracted`** (e.g. `${hasInteracted ? '' : 'animate-slide-up-sheet'}`) so the open keyframe doesn't re-run during snap-back / close-out and fight the inline `transform` driven by `sheetStyle`. Using `isDragging` alone is insufficient — once `isDragging` flips back to false (release), the keyframe re-applies on the next render and the `translateY(100%) → translateY(0)` ramp visually overrides the glide.

### Gesture behaviour

| Phase | Behaviour |
|---|---|
| Touch start on handle | Captures finger Y + `performance.now()`. No visible change yet. `hasInteracted` flips to `true`. |
| Move dy < 6 px | Dead-zone — ignored, native scrolling/pull-to-refresh still possible. |
| Move dy ≥ 6 px | Commits to drag. `e.preventDefault()` blocks scroll/pull-to-refresh. Sheet follows finger. |
| Release dy < 100 px and v < 0.5 px/ms | Snap back: `dragOffset → 0` via inline `transition: transform 200ms cubic-bezier(0.22, 1, 0.36, 1)`. Sheet stays open. |
| Release dy ≥ 100 px **or** v > 0.5 px/ms (and dy > 16 px) | Snap close: `isClosing` flips on, transition engages, `dragOffset` ramps from current value to `window.innerHeight` over `closeAnimationMs`, then `onClose()` fires. **No intermediate snap to 0.** |
| Touch cancel | Snap back to 0 with the same transition (consistent with release-without-commit). |

### Coexistence with other patterns

- **Tap-outside-to-close** stays wired via the existing backdrop `<div>` — independent code path, unaffected by the gesture hook.
- **Tap-on-handle** is treated as a no-op (touch starts and ends inside the dead-zone → no offset → no commit). `hasInteracted` does flip true, but with `dragOffset === 0` the inline transform stays at `translateY(0)` and the visible state matches the open state.
- **iOS pull-to-refresh** is blocked because `touchmove` is non-passive and calls `preventDefault()` once we cross the dead-zone.
- **Internal scrolling** (e.g. emoji grid, GIF results, folder space list) is **untouched** — `handleProps.onTouchStart` is bound to the header element only, so scroll containers below it never enter drag mode.
- **Open animation** (`animate-slide-up-sheet` for `MobileFolderSheet` / `MobilePickerSheet` / `ScreenShareSheet`, the `translate-y-full → translate-y-0` flip for `MobileVoiceJoinSheet`) is gated by `!hasInteracted`. After the first touch, the open class never re-applies for the rest of the sheet's lifetime; the inline `transform` + transition becomes the sole animator for both snap-back and close-out.

---

## Z-Index Layers

| Layer | Z-Index | Component |
|-------|---------|-----------|
| Stacked screens | `z-10` | MobileScreenStack pushed screens |
| Game iframe | `15` | `GameSession`, over its slot in the voice grid |
| DMs FAB | `z-20` | MobileDmsScreen new DM button |
| Group info save bar | `z-30` | MobileGroupDmInfo edit mode |
| Voice join sheet | `z-50` | MobileVoiceJoinSheet |
| Chat composer | `z-[110]` | MessageInput |
| Dialogs | `z-[200]` | Modal |
| Screen-share sheet | `z-[200]` / `z-[201]` | ScreenShareSheet backdrop / content |
| Toast container | `z-[300]` | ToastContainer (positioning differs by mobile state — see Toast Positioning) |
| Bottom sheets (backdrop) | `z-[300]` | MobileFolderSheet, Add Space sheet, MobilePickerSheet, ContextMenu |
| Bottom sheets (content) | `z-[301]` | MobileFolderSheet, Add Space sheet, MobilePickerSheet, ContextMenu |

---

## Toast Positioning

`packages/web/src/components/ui/ToastContainer.tsx` is a single shared component. On desktop it renders at `bottom-6 right-6` (anchored bottom-right). On mobile the container is repositioned to clear the bottom chrome and center horizontally so toasts don't get cropped against narrow viewports or hidden behind voice/nav controls.

The mobile bottom offset is computed via `resolveMobileBottomOffset(hasStack, topScreen, inVoice)` and added to `var(--safe-bottom)`:

| Mobile State | Bottom Offset (above `var(--safe-bottom)`) | Rationale |
|---|---|---|
| `topScreen === 'voice-full'` | `72px + 12px` | Clears `MobileVoiceFullScreen` control bar (round buttons in a `glass-bubble`); bottom nav + mini-bar hidden in this mode |
| Stack non-empty + in voice | `64px + 12px` | Clears `MobileVoiceMiniBar` (sits above the stacked screen since the bottom nav is hidden when stack non-empty) |
| Stack non-empty + no voice | `12px` | Pushed screens have no bottom nav and no mini-bar |
| Root tab + in voice | `56px + 64px + 12px` | Clears `MobileBottomNav` (56px) + `MobileVoiceMiniBar` (~64px) stacked above |
| Root tab + no voice | `56px + 12px` | Clears `MobileBottomNav` only |

On mobile the container also uses `left-3 right-3` + `items-center` instead of `right-6` so toasts center horizontally with `max-w-[320px]`. This avoids horizontal overlap with bottom-bar controls (which span the full mobile width via `mx-2`) and stays inside the safe-tap zone on narrow screens.

The container subscribes to `useUIStore.isMobile`, `useUIStore.mobileStack`, and `useVoiceStore.currentVoiceChannelId`, so the offset re-computes reactively whenever any of those change — no manual repositioning needed when the user enters/exits voice or pushes/pops a screen while a toast is on screen.

---

## Loading Skeletons (Mobile Inventory)

Mobile uses the same `.skeleton` / `.skeleton-bar` / `.skeleton-circle` / `.skeleton-block` CSS primitives as desktop (see `docs/systems/design-system.md`) plus the shared `useDelayedLoading` hook (200 ms threshold + 300 ms minimum display time). All skeleton placements are content-plane elements rendered on the matte surface — never glass.

| Site | Loading source | Status |
|---|---|---|
| App boot (root layout pre-`useAuth.user`) | `useAuth.isLoading` (gated by `useDelayedLoading` in `AppLayout`) | Shared with desktop — `AppLayout` returns the boot skeleton before the mobile/desktop branch split, so both paths show it during cold start |
| `MessageList` initial + pagination | `chatStore` per-channel `isLoading` / `isLoadingMore` | Shared with desktop — `MessageList` is rendered inside both `MainContent` (desktop) and `MobileChatScreen` (mobile) |
| `MobileSpacesScreen` channel list | `useSpaceStore.loadingSpaceId === selectedSpaceId` | Mobile-specific render, mirrors desktop `ChannelSidebar`. Empty-state mascot is settle-gated on `loadedSpaceIds` to avoid flashing during the pre-skeleton load window (see "Empty-state mascot — settle gate" above) |
| `MobileMembersScreen` member list | pending channel viewers, or `useSpaceStore.loadingSpaceId === spaceId` | Mobile-specific render, mirrors desktop `MemberSidebar` |
| `FriendsPage` (mobile) | `socialStore.isLoading && friends.length === 0 && requests.length === 0` | Shared component; renders `LoadingSpinner` (no skeleton) — used unchanged on mobile |
| `GifPicker` (mobile sheet) | per-fetch local state | Shared component; uses `animate-pulse` placeholder tiles — used unchanged on mobile |

**Sizing rule:** mobile skeleton rows must match the row geometry of the real content for that screen so the populate is smooth and no layout shift occurs. The `MobileSpacesScreen` channel-row skeleton is `px-3 py-2` with a `w-4 h-4` icon (~36 px row); the `MobileMembersScreen` row skeleton is `gap-2.5 px-2 py-2.5` with a `w-9 h-9` avatar (~52 px row). Both use staggered `animationDelay` so the shimmer cascades across rows rather than pulsing in lockstep.

**Why no shared `<Skeleton />` primitive:** the project's established pattern composes the existing CSS classes inline at each site (see `AppLayout.tsx`, `ChannelSidebar.tsx`, `MemberSidebar.tsx`, `MessageList.tsx`). Each site needs row geometry that matches its specific layout, so a parameterized component would either over-abstract (`<Row count={N} avatarSize={S} ...>`) or duplicate the inline approach. Adding a JSX wrapper over `<div className="skeleton">` would also obscure the visual diff between the placeholder and the real row it replaces.

---

## LocalStorage Persistence

The uiStore uses `zustand/persist` with `partialize`:

```ts
partialize: (state) => ({
  memberListOpen: state.memberListOpen,
  lastChannelPerSpace: state.lastChannelPerSpace,
  rightPanelWidth: state.rightPanelWidth,
  leftPanelWidth: state.leftPanelWidth,
})
```

Only these persist (key `backspace-ui-settings`); the panel widths are desktop's. Mobile navigation state (`mobileScreen`, `mobileStack`) is ephemeral and resets on page reload.

`lastChannelPerSpace` is used by `MobileSpacesScreen` to remember the most-recent text channel for each space (via `setLastChannel`), and by `AppLayout`'s desktop auto-select effect to land on that channel when the user opens a space without a channelId. It is NOT what the mobile Spaces bottom-nav tap reads — that reads `useSpaceStore`'s `currentSpaceId ?? lastSelectedSpaceId` (see "Tab Tap Behavior" above). `lastSelectedSpaceId` itself lives in `useSpaceStore` and is intentionally NOT persisted — only the in-session sticky-memory semantic matters.
