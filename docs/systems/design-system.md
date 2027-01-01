# Design System — "Aether Drift"

The look of every client: the apps for computers and Android, and the page in a browser. All of them are drawn from the
same components (`crates/ui`) and the same stylesheet.

## Where it is

| Path | What |
|---|---|
| `crates/ui/styles/base.css` | colours, glass, inputs, animations |
| `crates/ui/styles/{stickers,emoji,touch,motion,code,fields}.css` | one part each. A later one can change what an earlier one says |
| `crates/ui/styles/tailwind.config.mjs` | the names that Tailwind has for the colours, and the variants `desktop:` and `touch:` |
| `crates/ui/assets/style.css` | **written by `pnpm style`**, never by hand |
| `crates/ui/assets/{fonts,icons,sounds}` | what is packed into the clients |
| `crates/ui/src/parts/` | small components: buttons, switches, pictures of people, short messages |
| `crates/ui/src/layers/` | what floats: dialogs, menus, sheets |

**After every change to a style or to a class in `crates/ui/src`, run `pnpm style` and commit the result.**
`scripts/ui-style.mjs` looks for the classes in the Rust files, so a class that is put together from pieces is not found:
write it whole. `--check` fails in CI if the file is out of date.

The script also changes what only works on a page. The apps draw no document of their own, so theme, language and kind of
window are attributes of `#root` and not of `<html>`, and what somebody told their system
([less motion](#less-motion-and-less-transparency)) is an attribute too.

---

## Principles

- Calm over flashy. Warm over cool.
- Quiet glass (felt, not seen). No decorative gradients. Minimal shadows.
- Two materials: solid matte panels for content (75%), frosted glass for controls that stay (25%).
- Whoever wants less transparency gets solid surfaces.
- NOT a Discord clone — Veyvox has its own visual identity.

## Settings organization

The menu has four groups, the same in the window and on a phone (`SettingsTab::groups`): the account, which is the same
everywhere, with its privacy; this device; the rest; and the server, for its admins. Every page has an icon made of lines.
The page that is open has `bg-accent-primary/15` and its icon the primary colour. Signing out has a box of its own below the list and does
not scroll away. The version of the server and the link to its source are on the page of the terms, and on the sign-in screen.

The pages of the settings split on ownership. **Appearance** holds what belongs to this device: theme, language and
interface scale. It is kept locally and works on the sign-in screen, before there is an account. **Account** holds what lives
on the server and follows the person to any device: profile, credentials, deletion. The colours of a picture and a banner
look like appearance and are not, because other people see them. A new choice about how things look goes into Appearance, not
into Account or Desktop: in a browser "Desktop" only offers the app, so nobody could reach it there.

### The parts of a page

Every page of the settings, of the settings of a space, a channel and a category and of the friends, and the windows that make these or invite somebody, are made of these and have no colour, height or radius of their own. The classes are in
`crates/ui/styles/settings.css`, and `scripts/settings-style.test.mjs` watches over it.

| What | Class | Radius |
|---|---|---|
| Box around what belongs together | `.card` | 12px |
| Part of a box | `.panel` | 8px |
| Button | `.btn` with `.btn-primary`, `.btn-quiet`, `.btn-danger` or `.btn-danger-quiet`; 36px high | 8px |
| Button beside a line of text | also `.btn-small`; 32px high | 8px |
| Button that is an icon | `.btn-icon` | 8px |
| One of a few things to choose | `.option` with `.option-on` or `.option-off` | 8px |
| The same with a picture above its name | `.choice` with `.choice-on` or `.choice-off` | 8px |
| Field | `.input-standard` and the others, 36px high here; in tables also `.field-small` | 8px |
| Something to know | `.note` with `.note-danger`, `.note-warning`, `.note-good` or `.note-news` | 8px |
| Badge | `.tag` with `.tag-plain`, `.tag-good`, `.tag-warning` or `.tag-danger` | round |
| Icon at the head of a setting | `.tile` | 8px |
| One of the lists of a page | `.page-tab` with `.page-tab-on` or `.page-tab-off` | 8px |

What can be used is `accent-primary`, what deletes or failed is `accent-rose`, a warning is `accent-amber`, and what
runs well is `status-online`. Text on them uses `txt-danger` and `txt-warning`, which can be read in both themes. The bar
to save floats and is round, as everywhere in the app. Other windows do not use these classes yet.

A window with this look is a `Dialog` with `is_bare` and a `Pane` in it (`windows/space_parts/pane.rs`): 12px at its corners,
`.form-page` around its fields, and the buttons below a line, where they stay while the rest is scrolled. A space is shown by
`SpaceCard` (`windows/space_parts/card.rs`), while it is made, changed or entered: the card always looks as the form says.
Where one window makes several things, `Ways` changes between their forms, and `Tiles` chooses one of a few things with a
picture and says below what it means (`windows/space_parts/choose.rs`).

## Themes

**Automatic** (the default) follows the system, also while the app is open; **Light** and **Dark** override it. The choice is in
the settings of the device (`crates/ui/src/settings.rs`).

- `data-theme="light|dark"` on `#root` says which one it is.
- In a browser `crates/web/page/start.js` sets it before the first drawing, so that a light page is never dark for a moment. The
  app has the last word, and also sets `theme-color` and `color-scheme`.
- The bar of the window and the bars of Android follow it.
- Every colour in `base.css` has a dark value (`:root`) and a light one (`:root[data-theme="light"]`). A new one needs both.
- The light theme separates surfaces by depth, not by lines alone: the strip of spaces and `--bg-base` are the darkest, then the
  columns at the sides, then the conversation. Pure white is only for what floats (glass) or is raised (`--bg-card`).
- Text and accents have a contrast of at least 4.5:1 on all surfaces in the light theme. No test checks it: calculate it for
  a new colour.

| Use | For |
|-----|-----|
| `bg-tint/*`, `border-tint/*`, `ring-tint/*` | Washes, hairlines and rings over a surface: they lighten the dark theme and darken the light one. Not `white/*` |
| `bg-well/*` | A sunken area, instead of `black/*` |
| `text-txt-faint`, `opacity-faint` | Placeholders, secondary actions and offline names: 60% in the dark theme, 85% in the light one, where 60% does not read |
| `text-on-accent` | Text on a pastel accent |
| `bg-thumb` | The knob of a switch or slider |
| `text-white`, `black/*` | Only over media, over `accent-primary`, or as the shade behind a dialog |
| `.theme-dark` | Keeps a part dark in both themes: calls, large pictures, the choice of a screen to share |
| `readable()` (`parts/readable.rs`) | Colours of roles and owners as text. People pick them on a dark screen; the light theme darkens them to 4.5:1 |

Check every visual change in both themes.

## Touch

`data-touch` is there while a finger is what the device is used with: phones and tablets, not laptops with a touch screen. A
tablet has columns **and** `data-touch`, so layout and input are separate questions ([mobile-ui.md](mobile-ui.md#two-questions)).

- `touch:` applies then and wins over `desktop:`. Controls are at least 40px there (`touch:min-h-10`, `touch:w-10`), rows of menus
  and lists 44px.
- `.touch-hit` gives a small icon button a square of 40px to tap without changing its look. Not for rows below each other, where
  the squares would overlap.
- Nothing may depend on hover. `hover:` applies only where there is a mouse (`hoverOnlyWhenSupported`), so a control that appears
  on hover needs a `touch:` counterpart or an entry in the menu of a long press. Tooltips never open.
- What a finger drags needs `data-drag`, or the page scrolls instead.

## Interface scale

50–250% in steps of 25%, 100% by default. The choice belongs to the device and applies before anybody signs in
(`crates/ui/src/settings.rs`).

50% is for whoever wants much on the screen, not a size to recommend: common labels of 10–11px are then only 5–5.5px.

How it is done depends on the client, and is behind `Host::set_scale`:

| | How |
|---|---|
| Apps | the engine draws the whole page larger. Lengths, places and the units of the window are all counted in the pixels of the page. On a computer the page never gets narrower than 768 pixels by it |
| Browser | CSS `zoom` on `<html>`, and the factor in `--interface-scale`. It is independent of the zoom of the browser itself |

Two things follow for the code, which is the same for both:

- **Places in a browser are counted in pixels of its window**, sizes in those of the page. So take the place of an element, the mouse
  or a finger only from `crates/ui/src/measure.rs`, which divides by the factor. What is put next to something uses `layers/`.
- **`vh` and `vw` in a browser do not know about the zoom.** Use `--app-vh`, which is one hundredth of the height divided by the
  factor: `max-h-[calc(85*var(--app-vh))]`, or `h-screen`. With `100vh` something is higher than the window at 150%.

`--safe-top` and `--safe-bottom` are divided in the same way.

The layout changes by the size of the page, so a larger scale can turn columns into the screens of a phone. Use `desktop:` for
that, not `md:`: a question to the browser about its width does not know about the scale. The exact rule is in
[mobile-ui.md](mobile-ui.md#two-questions).

## Less motion and less transparency

What somebody told their system is `data-motion="less"` and `data-glass="less"` on `#root`. In the stylesheet write
`@media (prefers-reduced-motion: reduce)` or `prefers-reduced-transparency` as usual: `pnpm style` turns them into the
attributes. A new animation that goes on without end needs a still state there.

---

## Color Palette

### Matte Surfaces (CSS vars, RGB channels)
| Var | Role |
|-----|------|
| `--bg-base` | App background |
| `--bg-bar` | The bar of the window. No surface below it has this colour, so that it always stands out |
| `--bg-channel` | Column of the channels (dark #1a1a23) |
| `--bg-chat` | Conversation (dark #13131a) |
| `--bg-members` | Member list |
| `--bg-card` | Sign-in cards, code blocks and solid dialogs (`bg-surface-card`): raised in both themes |
| `--bg-elevated` | Parts of a panel that do not float |
| `--bg-input` | Input backgrounds (sunken) |
| `--bg-overlay` | Overlay backgrounds |

### Pastel Accents
`--accent-mint`, `--accent-peach`, `--accent-lavender`, `--accent-sky`, `--accent-amber`, `--accent-rose`, `--accent-coral`

### Primary Action
`--accent-primary` (`#7c6cf6`, in the light theme `#5c4ad8`), `--accent-primary-hover`, `--accent-primary-active`

### Text Hierarchy
`--text-primary`, `--text-secondary`, `--text-tertiary`, `--text-category`, `--text-message`, `--text-link`, `--text-positive`, `--text-warning`, `--text-danger`

### Interactive States
`--interactive-hover`, `--interactive-active`, `--interactive-selected`, `--interactive-muted`

### Status
`--status-online`, `--status-idle`, `--status-dnd`, `--status-offline`

---

## Fonts

DM Sans by default (Latin and Vietnamese, which the packed subset covers); Inter for Russian and Ukrainian; the fonts of the
system for Chinese, Arabic, Hindi, Thai, Japanese and Korean. `base.css` chooses by the language of `#root`. Why is in
[localization.md](localization.md#fonts).

`.text-ui-body`, `.text-ui-label`, `.text-ui-caption` and `.text-ui-micro` (14, 13, 12 and 10px) are for dense surfaces such as
bookmarks.

---

## Brand

Veyvox uses the maintainer-supplied two-part V. The masters are `assets/brand/veyvox-app-icon.png` (boxed composition) and
`assets/brand/veyvox-symbol.png` (transparent symbol), which never change. `scripts/gen-icons.mjs` makes every other picture
from them: of the apps (`crates/package/icons/`), the tray and the windows (`crates/platform/pictures/`), the interface and the
page (`crates/ui/assets/icons/`), and Android (`crates/android/res/drawable/`).

Surfaces of the interface and the tray remain flat: lavender `#7c6cf6`, white on the lavender tile, and black plus alpha for the
menu bar of macOS. Icons that start the app keep the supplied dimensional artwork. Do not redesign the supplied logo or turn
pictures made from pixels into files described as vectors.

The approved cleanup removes only distant alpha <16 noise. Both original V components and an antialiased fringe of one pixel remain
intact; resizing, fills of one colour and framing affect only what is made from the masters. Changes to the geometry or a stronger
cleanup require another visual approval.

The outer corners of the boxed icon are transparent: only near-black matte outside its rounded purple outline is cleared. The
enclosed tile, both Vs and the RGB of the source are unchanged. Do not replace this with a new rounded rectangle, recolor the edge or
apply this rule to the standalone symbol.

The icon of macOS keeps the 824/1024 margin of Apple's grid. Other icons of the app use the boxed composition directly. The maskable
icon has an opaque plum ground and the colored V inside a central 60% square, within the safe circle. Regenerate with
`pnpm gen-icons`; look at real small, light and dark outputs and run `node --test scripts/gen-icons.test.mjs`.

The primary remains `#7c6cf6` (`--accent-primary`), not a pastel accent. The plum gradient (`#2a2740`/`#12101d`) belongs only to
the framing of icons, not to surfaces of the app. See `scripts/gen-icons.README.md` for all sizes.

---

## Surface Material Tiers

| Tier | Class | When to Use |
|------|-------|-------------|
| Structural | `bg-surface-*` | Permanent layout (columns, conversation, member list) |
| Strip | `.glass-strip` | The strip of spaces at the edge |
| Bubble | `.glass-bubble` | Controls that float and stay: the panel of a call, the field to write in, the bar of a call on a phone. Also sheets with a menu |
| Popover | `.glass` | Small floating surfaces (menus, popovers, the list of transfers). A menu has corners of 12px, its lines 8px |
| Modal | `.glass-modal` | Large dialogs in the middle |
| Pill | `.glass-pill` | Inline decorations (reactions, tags) |
| Pill (own) | `.glass-pill-mine` | An own reaction (mint) |

`.card` is no glass: it is the box around what belongs together on a page, as in the settings. It is a little lighter than
the page in the dark theme and nearly white in the light one. Do not write such a box with `bg-tint/…`, which is grey in
the light theme.

**Rule:** If it floats above the content, it's glass. Never use `bg-surface-elevated` for something that floats. The only exception
is the small `title` under the mouse, which the apps draw because a browser has one.

**Over a game** in a browser (`data-game-on-screen`, set by `crates/web/src/pages/game.rs`) every glass surface that floats is
solid; the strip of spaces stands beside it and stays glass. Blurring would make the graphics card read back each frame the game
draws. For the same reason nothing beside a game animates `box-shadow`, `filter` or opacity without end; use a still state.

**Behind a dialog:** `bg-black/50` — light enough for the blur of the glass to show through.

**Drop scrim:** `.drop-scrim` — the veil over a conversation while files are held over it: `blur(12px) saturate(110%)` over
`--glass-bg`, no border or shadow. It is a scrim, not a tier; what sits on it follows the tiers (a dashed frame, a
`.glass-bubble` label).

**Everything that floats goes through `Above`** (`crates/ui/src/layers/`), mostly by way of `Dialog`, `Confirm`, `Floating`, `Sheet`
or a menu. It is drawn at the end of the page, where nothing cuts it off, and also when something fills the screen. `Above`
knows what lies on top: Escape and going back close that, a click beside a popover closes it, and the focus returns to
where it was. Contexts from around it do not reach it, so what it needs is a property.

### Glass Material Properties
```css
.glass {
  backdrop-filter: blur(20px) saturate(120%);
  background: var(--glass-bg);           /* rgba(20, 20, 26, 0.52) in the dark theme */
  border: 1px solid var(--glass-border); /* rgba(255, 255, 255, 0.07) */
}
.glass-modal {
  /* Higher opacity: 82%, stronger shadow. Blur and tint on ::before (see Nested glass) */
}
.glass-pill {
  backdrop-filter: blur(12px) saturate(110%);
}
```

### Nested glass

A glass control inside a dialog (the "Save" pill over a list that scrolls) must blur the rows of the dialog under it. An element with
`backdrop-filter` is the backdrop root for everything inside it, and a nested `backdrop-filter` then blurs nothing: rows show through
sharp. So `.glass-modal` never puts `backdrop-filter` on the dialog itself. Its blur and tint sit on a `::before` layer behind the
content (`z-index: -1` inside `isolation: isolate`), and any tier in it blurs as it would on the page. Keep it that way for any new
surface that hosts glass: filter on a layer, not on the container.

**Without `backdrop-filter`** (an old browser) glass would be see-through over text. The `@supports not` block at the end of `base.css`
gives those surfaces a solid background; a new `.glass*` class needs an entry there.

Write `-webkit-backdrop-filter` first and `backdrop-filter` last: Safari before version 18 only knows the first, and everyone else shall
use the second.

---

## Fields

The sunken `surface-input` background makes the difference; standard, search and danger add only a hairline (`border-tint/[0.06]`) and
`shadow-input`. Do not add a stronger resting border.

| Tier | Class | When to Use | Focus |
|------|-------|-------------|-------|
| Standard | `.input-standard` | Fields in dialogs, settings, signing in | `ring-2` primary |
| Search | `.input-search` | Search bars, filters | `ring-1` primary |
| Embedded | `.input-embedded` | Inside glass (the field of a conversation, search in a popover) | none |
| Danger | `.input-danger` | Confirming something that destroys | `ring-2` rose |

Override padding and size with utilities: `input-standard w-full py-2.5`.

On a phone and under a finger every field has letters of 16px, with `!important`: Safari on iOS enlarges the page when a field
with smaller ones gets the focus. A new field needs nothing for that.

Boxes to tick, sliders, choices and switches are drawn by `parts/controls.rs`, not by the system: they look the same in every client.
`fields.css` gives them the colours that browsers give theirs.

**Films and songs** (`crates/ui/src/films/`) have the same player everywhere. A film nobody played yet shows its picture, a
large button in `accent-primary` and how long it is. While it plays its buttons are on `glass-bubble` over it and go after
2.5 s without a movement; then a thin line at the bottom still says how far it is. The line of time says the moment under
the mouse. Space, the arrows, `M` and `F` do what one expects.

---

## Unread and attention indicators

| Colour | Meaning | Used by |
|--------|---------|---------|
| `accent-rose` / `bg-notification` | Someone is waiting on you: unread messages, mentions, people who want to be friends | dots of channels, the tabs of a phone, the numbers in the strip of spaces (`CountBadge`, dark text; that of a muted space is `interactive-muted`) |
| `accent-amber` | Informational, no one is blocked: a new version of the server | the settings |

Exception: the tab "You" of a phone has one rose dot for both. It already means "something of yours needs attention", and one dot in two
colours by its cause would read worse.

---

## Layout

On a computer the app has a bar of 32px on top, over everything (`--titlebar-inset`, 0 without one). What is `fixed inset-0` begins
below it; whatever else is placed on the whole window has to add that to its upper edge.

Three columns: the left one (312px by default) | the conversation | the right one (240px by default). On a phone and in a narrow window there
is one screen at a time instead: [mobile-ui.md](mobile-ui.md).

- The **right column** has the members of a space or the people of a group. The friends and a conversation with one person have none,
  and no button for it. One width for both: drag its left border, or
  focus it and use the arrow keys (Shift for bigger steps), within 180–420px. A double click restores 240px.
- Below 1024 pixels of the page (an upright tablet, a narrow window) it is a drawer over the conversation. It starts closed; a tap beside it,
  Escape, going back, or another conversation closes it.
- The **left column** has the channels of a space or the conversations, and the strip of spaces over its left 72px. Its border works the same, within
  252–492px; a double click restores 312px. It is opaque (`bg-surface-channel`).
- Both widths are kept on the device.

Lists of cards use `.card-grid`: one column on a phone, and otherwise `repeat(auto-fill, minmax(min(100%, 280px), 1fr))` with a gap of 1rem. It is
`auto-fill` and not `auto-fit` on purpose, because `auto-fit` collapses the empty tracks and stretches a single card over the whole row.
Any new list of cards uses this class rather than its own template.

---

## Shadows

| Name | Use |
|------|-----|
| `header` | Top bars |
| `elevation-low` | Subtle lift |
| `elevation-high` | Drawers, large pictures |
| `glass` | Glass surfaces |
| `input` | Fields |

---

## Animations

| Where | Names |
|---|---|
| Things that come | `animate-fade-in`, `animate-slide-up`, `animate-typing-in`, `animate-slide-up-sheet` (from the lower edge), `animate-slide-in-right` (a drawer, a screen of a phone) |
| Things that load | `.skeleton` with `.skeleton-circle` and `.skeleton-bar`; `animate-gradient-pulse` |
| The message somebody went to | `.message-jump-highlight` |
| A call that comes in | `animate-call-ripple`, `animate-call-glow`, `animate-call-button-glow`, `.call-refraction` |
| The soundboard | `.soundboard-bar` |
| A poke, and the creature (`motion.css`) | `animate-poked`, `animate-pokes`, `animate-floats`, `animate-breathes` and others |

In the apps an animation keeps the graphics card busy for as long as it runs. One without end that takes 1.5 seconds or more is drawn 30
times a second there, and not at all while nobody uses the window (`vendor/README.md`).

## Utility Classes

- `.no-scrollbar` — hides scrollbars
- `.scrollbar-thin` — thin ones of 4px

---

## Primitives

### Games

A game is a page of others in a sandbox, with its own styles. What surrounds it (the choice, its tile and the stage in a call) is
drawn with the tiers above. See [games-platform.md](games-platform.md).

### Radial Progress Ring

`transfers/progress.rs` draws it over a file that is being sent:

```css
background: conic-gradient(rgba(180, 220, 200, .85) <pct>%, rgba(255, 255, 255, .15) <pct>%);
```

The inner disk is `bg-surface-overlay`, above the picture below it. A paused ring is grey (`rgba(180, 180, 190, .5)`), a failed one is
`bg-accent-rose/30` with "!".

### Icons

An icon is the path of its shape: `parts/shapes.rs` and `pocket/shapes.rs`, or beside what uses it. `Icon` fills it, `Drawn` draws it as lines,
which is what the screens of a phone use. An icon alone in a button needs an `aria-label`.

### Avatar

`parts/avatar.rs` only shows: a picture, or the first letter over two colours, with a dot for the status. Clicking it does nothing.

**Colours.** Whoever has no picture gets the two colours that they chose, or some that follow from their id (`parts/gradient.rs`), so that everybody has the
same everywhere. A space uses `Family::Space`, whose colours and order are others. Pass its id and its colour wherever it is
shown, or it has two colours in one app.

**Who opens a profile.** `Opener` (`people/opener.rs`) does it for what is in it. Use it where a face or a name is the way to somebody and
nothing else owns the click. Do not give `Avatar` a click of its own: every row of a list has one in it.

| Surface | A click on the picture |
|---|---|
| Member, author of a message | the small card next to it (`people/card.rs`). On a phone the whole profile |
| Small card | the whole profile, and the card closes |
| Whole profile | nothing |

It always goes one step further, never sideways.

### AvatarStack

The picture of a group (`parts/stack.rs`), wherever one is shown. It is the picture that the group was given, or those of the others in it:

| Others | Layout |
|---|---|
| 0 | an empty circle with a small sign for a group |
| 1 | one picture with that sign, so that a group is not taken for a person |
| 2 | two at 70% of the size, one a little over the other |
| 3 | three at 62%, in a circle from the top |
| 4 | four at 58%, in a circle |
| more | three, and `+N` in the lowest place, which reads as "more behind these" |

The pictures lie on a circle that touches the edges of the box, so nothing is cut off. Each covers the next one clockwise. The border of 2px is inside
the size of a picture. **There is no dot for the status**: a group is a group.

### Floating placement

`Floating` puts something next to what it belongs to (`layers/placement.rs`): on the wanted side, on the other one if there is only room there, and
never closer than 8px to the edge of the window. It measures its own content first.

- `At::Element` is next to an element, `At::Place` where something was that may be gone, `At::Point` under the mouse.
- **Callers never compute places.** They do not know how large the content is, and a number that somebody assumed is wrong as soon as the content
  changes.
