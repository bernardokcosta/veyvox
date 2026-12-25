# Design System — "Aether Drift"

Styles: `packages/web/src/styles/globals.css`
Theme: `packages/web/tailwind.config.js`
Fonts: DM Sans by default (Latin and Vietnamese, which the bundled subset covers); Inter for the Russian and Ukrainian UI (bundled Cyrillic U+0400-052F); platform stacks for Simplified Chinese, Arabic, Hindi, Thai, Japanese and Korean; system fallbacks (see `docs/systems/localization.md`, "Fonts")

---

## Principles

- Calm over flashy. Warm over cool.
- Quiet glass (felt, not seen). No decorative gradients. Minimal shadows.
- Two-material system: solid matte panels for content (75%), frosted glass bubbles for persistent controls (25%)
- `prefers-reduced-transparency` → fall back to solid surfaces
- NOT a Discord clone — Veyvox has its own visual identity

## Settings organization

Settings tabs split on ownership. **Appearance** holds preferences that belong
to this browser or app: theme, language and interface scale. They are stored locally and they work on the login screen, before
there is an account. **Account** holds what lives on the server and follows the
user to any device or instance: profile, credentials, deletion. Avatar and
banner colours look like appearance and are not, because other people see them.
A new presentation preference goes in Appearance, not in Account or in Desktop
(the browser shows the Desktop tab only as a download offer, so a preference
placed there would be unreachable outside the app).

## Themes

**Automatic** (the default) follows the operating system, also while the app is
open; **Light** and **Dark** override it. The choice is saved per browser or app
in `backspace-theme` (`stores/themeStore.ts`).

- `public/theme-init.js` sets `html[data-theme="light|dark"]` before the first
  paint. `platform/theme.ts` takes over when the app starts and also updates the
  `theme-color` and `color-scheme` meta tags. `platform/theme.test.ts` checks that
  the two agree; change them together.
- The desktop title bar follows `theme-color` (desktop.md). The Android shell
  reports the system theme and receives the one on screen (mobile-native.md).
- Every colour token in `globals.css` has a dark value (`:root`) and a light one
  (`:root[data-theme="light"]`). A new token needs both.
- The light theme separates surfaces by depth, not by lines alone: the space
  strip and `--bg-base` are the darkest, then the side columns, then the
  conversation. Pure white is only for what floats (glass) or is raised
  (`--bg-card`). `theme.test.ts` checks the steps between surfaces and that
  text and accents keep 4.5:1 on all of them.

| Use | For |
|-----|-----|
| `bg-tint/*`, `border-tint/*`, `ring-tint/*` | Washes, hairlines and rings over a surface: white in the dark theme, black in the light one. Not `white/*` |
| `bg-well/*` | A sunken area, instead of `black/*` |
| `text-txt-faint`, `opacity-faint` | Placeholders, secondary actions and offline names: 60% in the dark theme, 85% in the light one, where 60% does not read |
| `text-on-accent` | Text on a pastel accent |
| `bg-thumb` | The knob of a switch or slider |
| `text-white`, `black/*` | Only over media, over `accent-primary`, or as a dialog backdrop |
| `.theme-dark` | Keeps a subtree dark in both themes: calls, image preview, video controls |
| `useReadableColor()` | Role and owner colours as text. People pick them on a dark screen; the light theme darkens them to 4.5:1 |

Check every visual change in both themes.

## Touch

`initializeTouchInput` (`platform/touchInput.ts`) keeps `html[data-touch]` while a
finger is the main pointer: phones and tablets, not laptops with a touchscreen.
A tablet has the desktop layout **and** `data-touch`, so input and layout are
separate questions. The media query alone is not enough: Android devices that take
a stylus report a fine pointer, so Android with a touchscreen always counts.

- `touch:` applies under `data-touch` and wins over `desktop:`. Controls are at
  least 40px there (`touch:min-h-10`, `touch:w-10`), menu and list rows 44px.
- `.touch-hit` gives a small icon button a 40px tap square without changing its
  look. Not for stacked rows, where the squares would overlap.
- Nothing may depend on hover. `hover:` applies only where hover exists
  (`hoverOnlyWhenSupported`), so a control revealed on hover needs a `touch:`
  counterpart or an entry in the long-press menu. Tooltips never open.
- A long press opens the context menu of what is held, on tablets too.
- The composer does not take focus by itself: that would raise the keyboard.

## Interface scale

Appearance settings include a device-local interface scale: 50–250% in 25% steps,
default/reset 100%. `interfaceScaleStore` persists the percentage under
`backspace-interface-scale`; unsupported stored values fall back to 100%.
`main.tsx` applies it before mounting React, including auth pages and portals.
Its labels live in the `settings` namespace.

50% is an opt-in density setting, not a recommended reading size: common 10–11px
labels render at only 5–5.5px. The former 75% floor kept those labels at
7.5–8.25px; the lower floor accommodates users who want more content on screen,
but going lower would further compromise legibility. Default/reset remains 100%.

The web and Electron clients share root CSS `zoom`. This is independent of the
browser's own zoom controls. CSS viewport units do **not** compensate for CSS
zoom, so viewport-constrained surfaces use `--app-vh`, `--app-dvh`, and `--app-vw`
(one viewport unit divided by `--interface-scale`). Tailwind's `h-screen` and
`min-h-screen` use the same units. Keep Electron's title-bar reservation in
physical pixels using the shared `--titlebar-inset` (33px divided by the scale
under Electron, zero in the browser). `TitleBarStrip`, `SpaceSidebar` and
`ImagePreview` must all use this property rather than separate fixed offsets.

Safe-area and keyboard offsets use `--safe-top`, `--safe-bottom`, and
`--keyboard-inset`, which divide the corresponding environment lengths by the
scale. The viewport-token test rejects raw viewport units and environment
functions outside these definitions in production source.

`initializeInterfaceScale` updates `html[data-viewport="mobile|desktop"]` on
resize and scale changes using the same predicate as AppLayout: mobile below
768 layout pixels **or** below 600 unscaled viewport pixels (`window.innerWidth`)
**or** on a phone, whose `window.screen` has a shorter side under 600 pixels.
The narrow-viewport guard keeps 390–430px phones in MobileShell even at 50%,
when their effective layout width is 780–860px. Wider windows retain the scaled
768px breakpoint; 600px is the first width eligible for desktop at 50%.

The guard also decides the outcome at 75%, not only at the new floor: it applies
at any scale at or below 78.125%, so a 576–599px window renders MobileShell where
the scaled breakpoint alone would have kept the desktop grid. That is intended.
A physically narrow viewport is mobile regardless of scale; gating the guard on
scale would reintroduce the scale-driven shell flip it exists to prevent.

Use the `desktop:` Tailwind variant for app-shell responsiveness; raw media
queries ignore root zoom. Auth pages without a JS layout branch may keep `md:`.
When scale moves the appearance panel into MobileShell, route reconstruction
places the current channel below settings and remains idempotent in StrictMode.

`ImageCropModal` cancels root zoom only on the cropper container with
`zoom: calc(1 / var(--interface-scale, 1))`. react-easy-crop mixes visual DOM
measurements and pointer deltas with CSS pixels, so this subtree must operate
at effective 100%. The surrounding dialog controls retain the interface scale.
Validate both dragging and the exported crop pixels when changing this boundary.

DOM rectangles and pointer coordinates are visual pixels. Convert them with
`layoutPixels` / `layoutRect` before assigning CSS positions, sizes, or drag
offsets. `computeFloatingPosition` accepts visual rectangles and dimensions and
returns layout coordinates; its callers must not pre-convert them. Pure hit
tests comparing two visual coordinates do not need conversion.
For anchors created from layout constants, convert with `visualPixels` before
calling `pointAnchor` so floating-position conversion does not shrink them twice.

Changing scale dispatches `resize` to update floating surfaces and the effective
mobile breakpoint. The account settings stay accessible when crossing that
breakpoint. Native browser zoom and pinch gestures retain their normal behavior.

---

## Color Palette

### Matte Surfaces (CSS vars, RGB channels)
| Var | Role |
|-----|------|
| `--bg-base` | App background |
| `--bg-channel` | Channel sidebar (dark #1a1a23) |
| `--bg-chat` | Chat area (dark #13131a) |
| `--bg-members` | Member list |
| `--bg-card` | Sign-in cards, code blocks and solid dialogs (`bg-surface-card`): raised in both themes |
| `--bg-elevated` | Static structural panels only |
| `--bg-input` | Input backgrounds (sunken) |
| `--bg-overlay` | Overlay backgrounds |

### Pastel Accents
`--accent-mint`, `--accent-peach`, `--accent-lavender`, `--accent-sky`, `--accent-amber`, `--accent-rose`, `--accent-coral`

### Primary Action
`--accent-primary`, `--accent-primary-hover`, `--accent-primary-active`

### Text Hierarchy
`--text-primary`, `--text-secondary`, `--text-tertiary`, `--text-category`, `--text-message`, `--text-link`, `--text-positive`, `--text-warning`, `--text-danger`

### Interactive States
`--interactive-hover`, `--interactive-active`, `--interactive-selected`, `--interactive-muted`

### Status
`--status-online`, `--status-idle`, `--status-dnd`, `--status-offline`

---

## Brand

Veyvox uses the maintainer-supplied two-part V, not the historical backspace-key
glyph. The immutable raster masters are `assets/brand/veyvox-app-icon.png`
(boxed composition) and `assets/brand/veyvox-symbol.png` (transparent symbol).
`scripts/gen-icons.mjs` owns every derived web/PWA, desktop and tray image.

UI/tray surfaces remain flat: lavender `#7c6cf6`, white on the lavender home
tile, and black plus alpha for macOS templates. App-launch icons retain the
supplied dimensional boxed artwork. Do not redesign the supplied logo or turn
raster derivatives into files described as vectors. The sidebar uses the white
`/icons/logo-mark.png`; the colored symbol is `/icons/symbol.png`.

The approved minimal cleanup removes only distant alpha <16 noise. Both original
V components and a one-pixel antialiased fringe remain intact; resizing,
monochrome fills and platform framing affect derivatives only. Changes to the
geometry or stronger cleanup require another visual approval.

The maintainer separately requested transparent exterior corners for the boxed
app icon. Derivatives clear only edge-connected near-black matte outside its
rounded purple outline; the enclosed tile, both Vs and source RGB are unchanged.
The original opaque PNG remains immutable. Do not replace this with a new rounded
rectangle, recolor the edge or apply this matte rule to the standalone symbol.

macOS dock/ICNS artwork keeps the 824/1024 Apple-grid margin. Other app icons
use the boxed composition directly. The maskable icon has an opaque plum ground
and the colored V fitted inside a central 60% square, within the safe circle.
Templates use 22×22/44×44 canvases; Windows/Linux trays keep inset marks and
measured alpha-centroid centering. Regenerate with `pnpm gen-icons`; inspect real
small/light/dark outputs and run `node --test scripts/gen-icons.test.mjs`.

The Aether Drift primary remains `#7c6cf6` (`--accent-primary`), not a pastel
accent. The plum gradient (`#2a2740`/`#12101d`) belongs only to icon framing,
not application surfaces. See `scripts/gen-icons.README.md` for the full matrix.

---

## Surface Material Tiers

| Tier | Class | When to Use |
|------|-------|-------------|
| Structural | `bg-surface-*` | Permanent layout (sidebars, chat, member list) |
| Strip | `.glass-strip` | Persistent edge chrome (space sidebar) |
| Bubble | `.glass-bubble` | Persistent floating controls (voice bar, **chat composer**, voice mini-bar). Chat composer is a floating bubble on **both** desktop and mobile (`position: absolute`, sits above the message-list scroll area; messages scroll behind it). On mobile, its `bottom` value is driven by `useVisualViewportInset()` so it lifts above the iOS soft keyboard when one is open. See `docs/systems/mobile-ui.md` "Floating Composer" for the full pattern. |
| Popover | `.glass` | Small floating surfaces (context menus, popovers, tooltips) |
| Tray dropdown | `.glass` (popover) | `TransferIndicator` global panel — anchored under the channel-header icon. |
| Modal | `.glass-modal` | Large center-screen dialogs |
| Pill | `.glass-pill` | Inline decorations (reactions, tags) |
| Pill (own) | `.glass-pill-mine` | User's own reaction (mint-tinted) |

**Rule:** If it floats above the content plane, it's glass. Never use `bg-surface-elevated` for floating/overlay elements.

**Over a game:** while a game is on screen (`html[data-game-on-screen]`, set by `GameSession`) every glass surface that floats is solid; the space strip stands beside it and stays glass. Blurring would make the graphics card read back each frame the game draws. For the same reason nothing beside a game animates `box-shadow`, `filter` or opacity without end; use a still state.

**Modal backdrops:** `bg-black/50` — light enough for glass blur to show through.

**Drop scrim:** `.drop-scrim` — the veil `ChatDropOverlay` lays over a chat region while files are dragged onto it: `blur(12px) saturate(110%)` over `--glass-bg`, no border or shadow. It is a scrim, not a surface tier; what sits on it follows the tiers (a dashed `border-accent-primary/50` frame, a `.glass-bubble` label). Under `prefers-reduced-transparency` it becomes `rgb(var(--bg-elevated) / 0.92)` with no filter. It is `pointer-events-none` so the drag keeps targeting the elements below.

**Portal target — `usePortalContainer()`:** Every overlay (context menu, tooltip, popover, modal, screen-share picker) MUST portal through `usePortalContainer()` (`packages/web/src/hooks/usePortalContainer.ts`) instead of hard-coding `document.body`. The hook returns `document.fullscreenElement ?? document.body` and re-renders subscribers on `fullscreenchange`. Without this, anything portaled while an element (e.g. the voice container in fullscreen mode) is in the browser's Fullscreen API top-layer is rendered outside that layer and is invisible. Components mounted at App root that render with `fixed inset-0` (not just portals) must also portal through this hook for the same reason.

The shared `Modal` (`components/ui/Modal.tsx`) portals itself through this hook, so a caller mounts it wherever its state lives and never wraps it in another portal. Rendering in place is not safe: an ancestor with `transform`, `filter` or `backdrop-filter` becomes the containing block of a `fixed` element, and a dialog mounted inside the `.glass-strip` space strip rendered 72px wide. Overlays stack by portal order: a dialog or card opened from inside an open `Modal` is appended after it, so it draws above at the same `z-index`.

### Glass Material Properties
```css
.glass {
  backdrop-filter: blur(20px) saturate(120%);
  background: rgba(20, 20, 26, 0.52);    /* --glass-bg, dark theme */
  border: 1px solid rgba(255, 255, 255, 0.07);  /* --glass-border */
}
.glass-modal {
  /* Higher opacity: 82%, stronger shadow. Blur and tint on ::before (see Nested glass) */
}
.glass-pill {
  backdrop-filter: blur(12px) saturate(110%);
}
```

### Nested glass

A glass control inside a dialog (the Save/Discard pill over a scrolling list, the Cancel/Join pill of Join Space, a sticky blurred header) must blur the dialog's own rows under it. An element with `backdrop-filter` is the backdrop root for everything inside it, and a nested `backdrop-filter` then blurs nothing: rows show through sharp. So `.glass-modal` never puts `backdrop-filter` on the dialog element. Its blur and tint sit on a `::before` layer behind the content (`z-index: -1` inside `isolation: isolate`, `position: relative` unless a `fixed`/`absolute` utility places the dialog), and any tier nested in it blurs as it would on the page. Keep it that way for any new surface that hosts glass: filter on a layer, not on the container. The reduced-transparency fallback makes the layer solid (`--bg-elevated`). Workbench: `dev-glass-modals.html`.

**Without `backdrop-filter`** (an Android 10 WebView) glass would be see-through over text. The `@supports not` block at the end of `globals.css` gives those surfaces a solid background; a new `.glass*` class needs an entry there.

**Vendor prefix order is load-bearing.** In `globals.css`, write `-webkit-backdrop-filter` **first** and the unprefixed `backdrop-filter` **last**. Vite 8 minifies CSS with Lightning CSS, which folds a prefixed and an unprefixed declaration of the same property into one and keeps whichever came last. With the unprefixed line first, the build ships only `-webkit-backdrop-filter`, which Firefox does not implement, so every glass surface loses its blur there with nothing in the console. The same order applies to any other property written in both forms.

---

## Input Tiers

All defined in `globals.css`. The sunken `surface-input` background provides differentiation; standard, search and danger add only a hairline (`border-tint/[0.06]`) and `shadow-input`. Do not add a stronger resting border.

| Tier | Class | When to Use | Focus |
|------|-------|-------------|-------|
| Standard | `.input-standard` | Form fields in modals, settings, auth | `ring-2` primary |
| Search | `.input-search` | Search bars, filter inputs | `ring-1` primary |
| Embedded | `.input-embedded` | Inside glass (chat input, search popover) | none |
| Danger | `.input-danger` | Destructive confirmations | `ring-2` rose |

Override padding/size with utilities: `input-standard w-full py-2.5`

### iOS Auto-Zoom Suppression

iOS Safari auto-zooms (and shifts the viewport right) on input focus when the computed `font-size` is below 16px. The `html[data-viewport="mobile"]` and `html[data-touch]` rules in `globals.css` bump every input tier — and bare `<input>`/`<textarea>`/`<select>` plus `[contenteditable]` — to `font-size: 16px !important`.

`!important` is required because Tailwind utilities like `text-[15px]` (used on the chat composer textarea) and `text-sm` (used on form fields) are emitted in the `@layer utilities` block, which comes after `@layer components` in the cascade and would otherwise override the input-tier rules. There is no legitimate reason to use a `<16px` font-size on a mobile input, so the override is universally correct.

When introducing a new input or contenteditable surface, no extra work is needed — the global rule covers it.

---

## Unread and attention indicators

| Colour | Meaning | Used by |
|--------|---------|---------|
| `accent-rose` / `bg-notification` | Someone is waiting on you: unread messages, mentions, pending friend requests | channel unread dots, mobile bottom-nav badges, the mention badge of a space, the unread badge of a conversation and the friend requests on the home button in the space sidebar (`UnreadCountBadge`, dark text; a muted space's badge is `interactive-muted`) |
| `accent-amber` | Informational, no one is blocked: an available instance update | settings tab and sidebar badges |

A settings section carries a count (`SettingsSection.badgeCount`) when the number
matters, or a dot (`SettingsSection.badgeDot`) when only the existence does. Both
render in `SettingsTabBar` and in the desktop sidebar sub-links.

Exception: the mobile bottom-nav "You" tab (`MobileBottomNav.tsx`) ORs the
update dot into its existing rose dot rather than showing a separate amber
one. That tab already means "something of yours needs attention" for incoming
friend/DM activity, and splitting one dot into two colours by cause would read
worse than a single dot with mixed causes — this is a deliberate exception to
the amber-means-update rule above, not a bug.

---

## Layout

3-column grid: left column (312px default) | main content | right column (240px default)
The right column hosts the space members sidebar, the group-DM roster, and the
friends activity list — one shared, user-resizable width for all three: drag the
column's left border (RightPanelResizeHandle) or focus it and use
ArrowLeft/ArrowRight (Shift = bigger step) within 180–420px; double-click
restores 240px. The width persists per device via uiStore.
Below 1024 layout px (`isCompactViewport`: an upright tablet, a narrow window)
the right column is a drawer over the conversation instead (`RightPanel.tsx`).
It starts closed; a tap beside it, Escape, back, or another conversation closes
it. Read `selectRightPanelOpen`, not `memberListOpen`, to know if it shows.
The left column hosts the space channel list and the home DM list behind the
same contract: drag the column's right border (LeftPanelResizeHandle) or focus
it and use ArrowLeft/ArrowRight (Shift = bigger step) within 252–492px (the
list itself spans 180–420px beside the 72px glass strip); double-click
restores 312px. The width persists per device via uiStore.
Glass server strip overlays left 72px of channel sidebar.
Channel sidebar fully opaque (`bg-surface-channel`).

The Friends page's Discover People list uses `.card-grid` in `globals.css`:
one full-width
column below the desktop breakpoint, and above it
`repeat(auto-fill, minmax(min(100%, 280px), 1fr))` with a 1rem gap. It is
`auto-fill` and not `auto-fit` on purpose, because `auto-fit` collapses the
empty tracks and stretches a list holding a single card over the whole row.
Any new card list uses this class rather than its own template.

---

## Shadows

| Name | Use |
|------|-----|
| `header` | Top bars |
| `elevation-low` | Subtle lift |
| `elevation-high` | Dropdowns, popovers |
| `glass` | Glass surfaces |
| `input` | Input fields |

---

## Animations

### Core
`fadeIn`, `slideUp`, `slideDown`, `typingFadeIn`, `gradientPulse`, `shimmer` (skeleton loading)

### Search and jump
`message-jump-flash` (class `.message-jump-highlight`: the row a search result or reply preview jumped to), `stepForward`, `stepBack`

### Call
`callRippleLiquid`, `callGlowSoft`, `callRefraction`, `callButtonBreath`

### Mobile
`mobile-screen-enter`, `mobile-screen-enter-active`, `mobile-screen-exit-active`, `slide-up-sheet`, `slide-in-right` (right drawer)

### Skeleton Loading
`.skeleton`, `.skeleton-circle`, `.skeleton-bar`, `.skeleton-block`

---

## Utility Classes

- `.no-scrollbar` — Hides scrollbars
- `.scrollbar-thin` — 4px thin scrollbars
- `.rounded-inherit` — Inherits border radius
- `.titlebar-drag` / `.titlebar-no-drag` — Electron window drag
- `.call-refraction` — Light shimmer overlay for call UI

---

## Primitives

### Games

Games are plugins drawn in a sandboxed iframe, with their own styles. The host
draws what surrounds them (the picker, the room tile and the stage in the voice
mosaic) with the tiers above. See [games-platform.md](games-platform.md).

### Radial Progress Ring

Used in `AttachmentProgress` overlays inside the optimistic bubble and the staged-files row. Implementation:

```css
background: conic-gradient(rgba(180, 220, 200, .85) <pct>%, rgba(255, 255, 255, .15) <pct>%);
```

Inner disk uses `bg-surface-overlay` to sit visually above the underlying tile thumbnail. A paused ring is grey (`rgba(180, 180, 190, .5)`). Failed-state ring uses `bg-accent-rose/30`.

### AvatarStack

Reusable group-DM identity widget at `packages/web/src/components/ui/AvatarStack.tsx`. Single source of truth for any rendered group-DM identity slot — sidebar rows, chat header, welcome header, settings modal hero, and mobile equivalents all consume it.

```ts
interface AvatarStackProps {
  members: User[];                        // already filtered to "other" members
  size: number;                           // outer box edge length in px (e.g. 32, 40, 80)
  border: 'channel' | 'chat' | 'modal';   // surface tier the stack sits on; controls tile border color
  iconUrl?: string | null;                // when set, renders the icon as a single image and ignores the stack
}
```

**Layout rules** (chosen by `members.length`, ignored entirely when `iconUrl` is set):

| Member count | Layout | `data-avatar-stack-layout` |
|---|---|---|
| 0 | Empty placeholder + small 12×12 group badge bottom-right | — |
| 1 | Single avatar centered in the box + 12×12 group badge bottom-right (distinguishes a 1-other-member group from a 1-on-1 DM) | — |
| 2 | Two avatars at 70% size with a 30% offset overlap (z-stacked) | `overlap` |
| 3 | Equilateral-triangle huddle: three 62%-size tiles arranged radially (top, bottom-right, bottom-left), neighbors overlap | `triangle` |
| 4 | Diamond huddle: four 58%-size tiles at the four cardinal points (top, right, bottom, left), neighbors overlap | `diamond` |
| 5-10 | Diamond huddle: three 58%-size tiles at the top/right/left points + a `+N` overflow tile occupying the bottom point, where `N = members.length - 3` | `diamond` |

**3+ member geometry.** Tiles are positioned radially around the box center on a circle of radius `R = (S − T) / 2`, where `S` is the box edge length and `T` is the tile size (`0.62·S` for 3 members, `0.58·S` for 4+). The first slot starts at `−90°` (top) and remaining slots are evenly spaced clockwise (`360° / slotCount` apart). This makes the farthest edges of each tile graze the box's bounding rect — no clipping, no wasted whitespace — and produces the same "huddle of overlapping faces" aesthetic as the 2-member overlap pattern at every member count. Z-index descends clockwise from the top slot so each tile tucks slightly under its clockwise neighbor (mirrors the 2-member case where the first tile sits on top of the second). The `+N` overflow tile always occupies the bottom diamond slot — reads as "more members behind these three" rather than "+N is one of the people".

`iconUrl` accepts a bare filename (resolved to `/api/uploads/<filename>`) or an absolute URL (`http`, `blob:`, `data:`, or `/`-prefixed) — passed through unchanged. When set, the entire box renders as a single rounded `<img>` filling the box.

**Status dots are deliberately omitted** regardless of member count — a group is a group. The 1-on-1 path keeps its presence dot via the direct `Avatar` component.

**Hooks-in-loop safety:** each rendered slot is its own `<AvatarTile>` component so `useCanonicalUserView` is called exactly once per slot, never inside a variable-length `.map()`.

### Avatar vs ProfileAvatar

Two components, one deliberate split:

| Component | Role |
|---|---|
| `Avatar` (`ui/Avatar.tsx`) | Purely presentational. Takes `user` for the native ID gradient, avatar colour and status dot. Clicking it does nothing unless the caller passes `onClick`. |
| `ProfileAvatar` (`ui/ProfileAvatar.tsx`) | `Avatar` plus the profile card. Opens `UserProfilePopout` anchored to its own box, stops propagation so it wins over an enclosing row handler, and stays inert while `user` is undefined. |

**Rule:** an avatar is only a profile trigger when it is a `ProfileAvatar`. Never re-add an implicit "open the profile if a `user` prop is present" branch to `Avatar` — passing `user` is how *every* avatar gets its colour, so that branch silently turns the picture inside the profile card, the settings preview, the avatar-upload button and every row in a modal into a trigger. It also made the card re-anchor to its own picture and walk across the screen on repeated clicks (issue #37).

Use `ProfileAvatar` when the avatar is the primary way to reach that person's profile and nothing else owns the click. Use `Avatar` when an enclosing row, button or list item already handles clicks, or when the avatar depicts the surface it already sits on.

**Spaces through `Avatar`.** A space drawn with `Avatar` (the space settings header, the join page, the invite card in chat, the invite-friend dialog) passes `palette="space"`, the space id as `userId` and the space's `avatarColor`. The initials fallback then comes from `getSpaceGradient`, the function the space sidebar and every other space icon use, so a space has one colour everywhere. The default `palette="user"` uses `getAvatarGradient`, whose presets and hash order differ (`rose` and `coral` are other gradients, and a space with no stored colour hashes to a different preset).

**Escalation chain.** Clicking a face always moves one step deeper, never sideways and never nowhere:

| Surface | Picture click |
|---|---|
| Member tile / row / message author | Opens the preview card (`UserProfilePopout`) |
| Preview card | Opens the full profile modal (`UserProfileModal`) and closes the card |
| Full profile modal | Nothing — this is the terminus |

The middle step matters: an inert picture on the preview card is a dead end that forces the user down to the *View Full Profile* link. What it must never do is reopen the card itself — that is the drift bug from issue #37.

### Floating placement

Every floating surface places itself with `computeFloatingPosition` (`hooks/useFloatingPosition.ts`): preferred side → flip when it would overflow → clamp into the viewport, with an 8px viewport padding.

- Components with a live anchor element use the `useFloatingPosition` hook (tooltips, mention/search popovers, voice popovers).
- Components opened from a store keep the anchor's **rect** instead of an element — `uiStore.openUserProfile(user, anchor, placement)` stores `AnchorRect` + `Placement`, and `UserProfilePopout` measures itself and places off that. `pointAnchor(x, y)` builds a zero-size rect for the rare caller with no anchor element.
- `align: 'start'` lines the surface's leading edge up with the anchor; the default centres it on the anchor.

**Callers never compute coordinates.** A surface that is handed a finished `{ top, left }` cannot account for its own measured size, and any caller-side constant (an assumed card height, a hardcoded sidebar width) drifts the moment the content or the layout changes.

**Tile geometry contract.** Each `AvatarTile` renders at `size × size` with a 2px border (`box-sizing: border-box` from Tailwind preflight), so its content area is `(size − 4) × (size − 4)`. The inner `Avatar` is sized to that content area (`size − 2 · TILE_BORDER_WIDTH`) and centered geometrically on the tile via `flex items-center justify-center`, **not** by inline-flow placement. Both corrections are required: sizing the Avatar to the outer dimensions overflows the padding box and gets clipped off-center (visible disc remains centered, but the avatar's contents — image crop, initials gradient + letter — anchor at the padding-edge top-left and visibly drift toward the lower-right of the visible disc); relying on `Avatar`'s `inline-flex` placement makes the Avatar drift vertically by whatever the inherited `line-height` adds, independent of border. `TILE_BORDER_WIDTH` is exported from `AvatarStack.tsx` as the single source of truth for the `border-2` width and must be updated in lockstep with any future change to that class.

**Border tiers:** the surface tier the stack sits on determines the tile border color (so the tiles cleanly separate from the panel they overlap). `channel` → `border-surface-channel` (sidebar); `chat` → `border-surface-chat` (chat area / welcome header / chat header / mobile screens); `modal` → `border-surface-elevated` (modal hero and rows — there is no `surface-modal` token in `tailwind.config.js`).

**Usage sites:**

| Site | Size | Border | Notes |
|---|---|---|---|
| `DmListItem.tsx` (sidebar row) | 32 | `channel` | Pinned to the DM sidebar; `iconUrl={dm.icon}` |
| `SidebarDms.tsx` (kept and unread group DMs in the space strip) | 40 | `channel` | `iconUrl={dm.icon}` |
| `MessageList.tsx` `WelcomeHeader` (group-DM branch) | 80 | `chat` | Large hero on the empty-state header |
| `MainContent.tsx` chat header (group-DM branch) | 32 | `chat` | Replaces the people-icon for group DMs |
| `GroupDmSettings.tsx` (modal hero + member-row previews) | 80 / 36 | `modal` | Modal Overview tab |
| `MobileGroupDmInfo.tsx` (pushed-screen hero) | 80 | `chat` | Mobile info screen hero |
| `MobileDmsScreen.tsx` (DM list rows) | 40 | `chat` | Mobile sidebar parity with desktop `DmListItem` |
