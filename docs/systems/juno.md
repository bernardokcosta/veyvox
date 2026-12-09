# Juno: native voice games

Juno is an original, self-hosted 2–6 player shedding-card game for **space voice
channels**. It uses the selected native server's authenticated connection.
DMs and platform bot accounts are not supported.
The host can add built-in computer opponents for practice. Active tables
are ephemeral; completed-round XP is durable and belongs to its hosting space.
Supplied original artwork is served locally; no external game/image service or
new dependency is used.

## Ownership and files

- `packages/shared/src/juno.ts`: public cards, command/snapshot contracts and
  legal-card highlighting helper. It contains no hidden match state.
- `packages/server/src/games/juno.ts`: authoritative rules and ephemeral rooms.
- `junoStandings.ts` / `junoProgression.ts`: pure placements, atomic native XP
  awards, ranking and current sanitized profiles.
- `packages/server/src/routes/juno.ts`: authenticated transport, limits, audience
  and one-second lifecycle sweep; disposed on Fastify close.
- `packages/web/src/stores/junoStore.ts`: account/origin/channel-scoped state,
  revision and request-generation guards, pending-action/error handling.
- `packages/web/src/components/games/`: session lifecycle, table, tile, Games
  button, focused lobby/match/result/ranking views and container-responsive styling.
- `stores/junoPreferences.ts`: validated device-local game-only UI/dubbing and
  volume preferences. `JunoLocale` scopes existing catalogs to Juno; `JunoSettings`
  reuses the shared modal. `JunoMusic` and `audio/junoMusic.ts` own focused-only
  streamed music on the existing output bus.
- `packages/web/public/games/juno/`: 59 distinct fronts, one back and separate
  cosmic UI assets; hashes/source entries in `manifest.json`, provenance in README.

## Rules

The 108-card deck has four colors, one zero and two of each 1–9, skip, reverse
and +2 per color, plus four wilds and four wild +4s (each enabled special card
adds 4 copies, up to 132 cards total; six seats still deal from the same deck
and the discard pile recycles as before). With
the specials option off the deck is always this classic 108. The server shuffles with
`crypto.randomInt`, deals seven, and starts on a numeric discard. Match the
active color or face; a wild chooses the next color. A +4 is legal only if the
hand has no card of the active color. Without the stacking option there is no
stacking or +4 challenge.

Skip skips the next turn. Reverse changes direction and skips the opponent in
a two-player game. Without stacking, +2/+4 immediately draw for the next player,
who loses their turn; final-card penalties still apply before recording victory. A voluntary
draw offers only that drawn card if legal, otherwise passes immediately. There
is no draw-until-playable. A player may pass after drawing a playable card.

With two cards on your turn, press the **JUNO** logo button before playing down to
one. The server confirms the call without extending the timer; drawing clears it.
Forgetting opens a **ten-second report window** starting with the play down to
one; it never draws automatically. Another seated human may report outside their
own turn: the first valid report draws two without moving the turn or resetting
its timer. At exactly ten seconds a report is late, even between sweep ticks.
Without a report there is no penalty. Computers never report automatically;
spectators and the accused cannot report. Gaining cards, leaving or ending the
round closes the opportunity; separate misses have different ids and multiple
players can have independent windows. Late JUNO calls do not repair a miss.
First empty hand still wins immediately, closing all windows; reports never
reopen a result or change frozen XP. The draw pile recycles the discard except
its top card. If a complete
cycle cannot draw or play anything, the round ends in a draw.

### Rare memory card

Capable cohorts use 109 cards: the classic 108 plus exactly one `memory` card
(supplied Alzheimer artwork). It plays over any face/color without choosing or
changing the active color and cannot be the numeric initial discard. The next
player in the current direction receives `memoryCurse: {id,targetUserId}`.
Only that player's hand, middle pile and active color are concealed.

The affected player selects an owned opaque slot blind. A matching color or
legal wild clears the curse and plays normally, including skip/reverse/draw/JUNO/
victory effects; a blind wild retains the active color. +4 still requires no
active-color card in hand. A wrong choice retains the attempted private card,
draws up to two, clears the curse and passes once. `lastMove.type: memory_miss`
contains only actor, actual amount and confirmed id, not the attempted card.
Ordinary draw/pass are refused during the curse. The same 45-second deadline
draws two/passes on expiry; no automatic mutation retry. Invalid/unowned ids,
stale revisions and out-of-turn requests never become extra penalties.

Two-card JUNO calls and independent valid reports remain available; reports do
not clear the curse or reset the turn timer. An affected player leaving clears
it without transferring it; ending/expiring the round also clears it. A last-card
memory play wins normally without cursing a finished round. Cursed computers
choose a fair random opaque slot; their selector cannot receive faces or color.
Practice/XP/settlement rules are unchanged.

### Rare Entorpecido card (1.17.13)

Cohorts supporting memory and Entorpecido use at least 110 cards: classic 108, one memory and one colorless
`intoxicated`. Like memory, it plays over any color/face without choosing or
changing the color, cannot be the initial discard, and affects the next player
in the current direction. `intoxication: {id,targetUserId}` lasts for that turn
only. Announce/report and a playable draw retain it; a play, pass, turn-ending
draw, timeout, departure or result clears it, including a two-player skip that
immediately gives the same player a fresh turn. Final-card victory applies no
status to a finished round.

The server validates ordinary ownership/legality/color/revision before crypto RNG.
On a valid non-wild play, 50% resolves normally and 50% chooses a different owned
card as a failed attempt: no discard/effect/win, original cards stay in hand,
draw up to two and pass once. A one-card hand can still miss without inventing an
alternative. Public `intoxicated_miss` contains actor/id/actual amount; only its
actor's view may include `misplayedCard`. Other humans, computers and spectators
never receive that private face. With wild/+4, 50% instead picks uniformly from
the three colors other than the selected one (`intoxicatedColor: true`); there is no
extra draw-two punishment, and +4 legality/normal penalties remain intact.
Malformed/stale/unowned/out-of-turn attempts never become rerolls or penalties.
Computers use the same engine, their existing fair selector and practice rules.

Only the affected viewer gets mild scoped haze/chromatic fringe and a readable
one-turn 50% status. Card fronts remain visible and click targets do not move.
Reduced motion keeps static status/color feedback without drift or blur. The
confirmed miss may show the other card only to its owner, not flying into the
public discard. Supplied complete artwork/audio remain local and unchanged in
content; derived WebP/Vorbis hashes are in the existing asset manifest.

### Rare Pizza Maluca card

Fully capable cohorts use 111 cards, adding exactly one colorless `pizza` to
the existing 110. It plays over any color/face without choosing/changing color
and cannot be the initial discard. Ordinary last-card victory wins immediately,
without a transfer or pause; otherwise every hand participates after discarding
the pizza. Crypto RNG uniformly rolls 1 through 5 for every hand, then clamps
the result to max(0, N - 1) original cards, selected without replacement.
Each card independently chooses an equally likely recipient from the other
players, with no total receipt limit (a player can receive more than five).
Selections precede all transfers, so incoming cards never cascade.
Unequal counts and split destinations are valid; zero outgoing cards are possible
only for a hand with at most one card. Equal net hand sizes can still hide real
exchanges of different card instances;
no exchange empties a hand, creates cards or changes direction/XP/practice rules.

Transferred instances retain `floured: true` through later moves, public play
feedback, discard and recycling for the whole round. Fresh rounds create clean
instances. Private hand and public played-card projections carry the marker;
opponent hands expose only aggregate `flouredCardCount`. Their capped back fans
are representative, never hidden slot/ID mappings. Memory-masked slots remain
opaque and neutral. Public `lastMove.pizzaTransfers` contains only
`{fromUserId,toUserId,amount}`, never transferred card IDs/faces/colors/indices.

`pizzaResolution: {id,remainingMs}` advertises the five-second server pause.
Play/draw/pass/announce/report are refused during it; leave/presence cleanup still
work. The existing sweep/read/command lifecycle releases the pause, with a full
45-second next turn and computer pacing beginning afterward. Valid report
deadlines are frozen, not expired/revived by animation time. Gaining cards clears
calls/opportunities; transfer alone down to one is not a missed JUNO. A deliberate
two-card pizza play down to one retains normal call/report rules only if the
author gains no cards, with the report window starting after the pause. Departure
cancels remaining travel/pause, keeps committed transfers and flour, preserves
only elapsed report pause and grants the surviving turn its full deadline.
An intoxicated failed attempt never activates pizza; a blind legal pizza clears
memory through the ordinary engine path. Results/expiry clear active resolution.

The supplied small pizza, card-back flights, light flour trail and impacts use
measured occupied hands and interface-scale conversion. Size is one third of
the local card height (discard fallback for spectators). At most 20 ghosts and
32 finite particles are allocated; animation handles/timers/observers expire or
cancel on layout/roster/access changes. Flour is an inset, clipped overlay in
the same 720:1056 wrapper as the face, not a differently transformed image.
The supplied texture's sparse alpha is densified with zero-offset shadows,
limited to 50% opacity and masked toward the edges. No flat white background is
added: the face center, numbers and colors stay clear. The original asset remains
unchanged, including on small representative opponent backs.
Reduced motion keeps static resolution/flour feedback without travel or spin.
Initial views/polls/reopening never replay the effect; the next-turn cue waits
until resolution ends. Media remains supplied pt-BR only, including the complete
approximately 2.2053-second `juno_pizza.ogg` on the existing effects/output bus.

`junoPizzaTimeline` owns the common public departure/arrival schedule for both
card flights and displayed hands. The author's occupied hand is visited first,
following the round direction; up to five cards depart with a 45ms stagger from
100ms after that hand's visit and arrive 700ms later, inside the five-second pause.
Departures clamp so every arrival lands at or before the pause end, which only
binds six-seat tables. All boundaries are rounded upward to integer milliseconds.
The schedule is complete (up to five flights per hand); the decorative ghost
layer separately renders at most 20 nodes spread across the schedule. Hands and native
animations share the first observation's start anchor, retained across polls;
native animation start times also account for delayed rendering/pending play,
and timeout delays are rounded upward so they cannot fire before a boundary.
`useJunoPizzaPresentation` temporarily projects the previous private view and
aggregate opponent counts onto that clock. The authoritative store is never
rolled back or replaced with cosmetic state. Previously known outgoing cards
disappear on departure; received, already-floured cards appear on arrival.
Representative mid-flight slot order does not expose or assert hidden
card-to-recipient identities. A missing/incompatible previous view, initial
late mount, reduced motion, resize/visibility cancellation, access/roster change
or resolution completion uses the committed view directly, without replay.

### Rare Monarca card

Fully capable cohorts use 112 cards, adding exactly one colorless `monarch` to
the existing 111. It plays over any color/face without choosing or changing the
active color and cannot be the initial numeric discard. Playing it as the last
card wins immediately without swapping. Otherwise, the player must choose
another seated player (`targetUserId`) and swap their entire hand with that
player's hand; under a blind Memory Curse, the server picks a fair random other
player. Card conservation and existing `floured` markers are preserved intact.
An intoxicated failed attempt never activates Monarca; during a pending stack
(`stackDraw > 0`), Monarca is refused. Swapping clears report windows for both
swapped players and resets the target's announcement without creating a missed
JUNO report window for receiving a one-card hand. Public `lastMove` names only
`userId` and `targetUserId`, never swapped card faces or IDs. Computers pick
the opponent with the fewest cards using public counts only.

`JunoMonarchPicker` renders a glassmorphic royal target picker showing each
eligible player's avatar, card count, mini card-fan preview and hand-size swap
comparison (`N ⇄ M`), with live seat highlighting, keyboard focus and Escape
cancellation. Confirmed swaps animate bidirectional counter-curving card arcs
between the measured actor and target seats with a midpoint royal starburst,
landing rings, a brief local hand pulse and a royal banner, plus the complete
1.835542s `juno_monarch.ogg` clip on the existing effects/output bus. Reduced
motion keeps only the static royal banner.

### Rare Zika card

Fully capable cohorts use 113 cards, adding exactly one colorless `zika` to the
existing 112. It plays over any color/face without choosing or changing the
active color and cannot be the initial numeric discard. Playing it as the last
card wins immediately without triggering the swap; during a pending stack
(`stackDraw > 0`), Zika is refused. Otherwise, it targets the next player in the
current turn direction: every non-numeric card in that player's hand (`skip`,
`reverse`, `draw2`, `wild`, `draw4`, `memory`, `intoxicated`, `pizza`, `monarch`)
is removed and replaced in place by a random numeric (`0–9`) card drawn from the
draw pile (recycling the discard pile beneath its top card if needed), and the
removed cards are shuffled back into the draw pile. Hand size, strict deck
conservation, `floured` markers and turn order are preserved (the targeted player
takes their turn immediately afterward with only normal cards). An intoxicated
failed attempt never activates Zika; a blind legal Zika clears Memory Curse
through the ordinary engine path. Public `lastMove` exposes only `targetUserId`
and swapped `amount` (0 when the victim already held only normal cards); private
`zikaSwap: { removed, added }` is serialized only to the targeted player.

`JunoZikaEffects` renders a neon cosmic beam and spinning rainbow-magenta vortex
over the victim's seat, bidirectional card flights between the victim and draw
pile, radial sparks, a glassmorphic Zika banner (with a dedicated escaped variant
when `amount === 0`), and — privately for the victim — a 3D card-flip swap
showcase revealing each removed special card morphing into its replacement normal
card plus a temporary neon highlight on the newly received cards in hand, paired
with the complete 2.415042s `juno_zika.ogg` clip on the existing effects/output
bus. Reduced motion keeps only the static banner and static swap summary.

### Rare Galinhauves card

Fully capable cohorts use 132 cards (108 classic + 4 copies of each of the 6
special cards: `memory`, `intoxicated`, `pizza`, `monarch`, `zika`, and
`galinhauves`). It plays over any color/face without choosing or changing
the active color and cannot be the initial numeric discard. Playing it as the
last card wins immediately without triggering the egg effect; during a pending
stack (`stackDraw > 0`), Galinhauves is refused. Otherwise, it targets the next
player in the current turn direction: crypto RNG selects 1 to 4 eligible cards
(those not already heavily egged) in that player's hand without replacement and
marks them `egg: 'heavy'`.

Heavily egged cards conceal their real face and color on both server and client:
the owner's `hand` and duo `partnerHand` receive redacted placeholder faces with
`egg: 'heavy'`, while opponent seats expose only aggregate `eggedCardCount`.
Outside a pending stack (`stackDraw === 0`), a player may attempt to play any
heavily egged card blind on their turn. If the real underlying card is legal, it
transitions to `egg: 'light'`, plays to the center discard pile with the subtle
egg-stain overlay visible, and resolves normally (a blind wild/+4 retains the
active color and a blind Monarca picks a fair random opponent). If the real card
is not legal, it stays in hand revealed with `egg: 'light'`, the player draws 2
cards, `lastMove.type: 'egg_miss'` publishes the penalty (with `misplayedCard`
serialized privately only to the actor), and the turn advances. Cards returned
to the draw pile on departure or Zika downgrade `egg: 'heavy'` to `egg: 'light'`
so hidden egged cards are never drawn from the deck. Bots receive redacted heavy
egg cards and play fairly.

`JunoGalinhauvesEffects` animates the supplied flying chicken sprite swooping
over the targeted player's hand/seat, dropping eggs onto each affected card with
golden splat rings, yolk droplets and drifting feathers, plus a glassmorphic
Galinhauves banner and an egg-crack penalty banner on `egg_miss`, paired with
the complete 3.275917s `juno_galinhauves.ogg` clip on the existing
effects/output bus. Reduced motion keeps only the static banners.

### Playable pizza workbench (development only)

Run `pnpm preview:juno`, then open
`http://127.0.0.1:5173/dev-juno-pizza.html`. It renders the real `JunoTable`,
commands, sounds and built-in bots, backed by a separate loopback-only
in-memory `JunoRooms` process on port 39998. Choose 2–6 seats and use the reset
button to restart. The initial deal swaps existing card instances so the player
owns the single pizza; production dealing is unchanged. The preview clock waits
for the first action so the opening pizza remains available while inspecting.
The spectator link shares the table but receives no private hand. There are no
accounts, persistent data, production API routes, voice connections or XP awards.
Mutations accept only the known local development origins. Neither the HTML entry
nor its client module is reachable from the production app/build.

## Space XP and ranking

At start, the room freezes its starter roster and round UUID. On `emptyHand`,
the winner is first and the other finishers rank by remaining count **after**
final-card draw penalties. Places 1–6 award base 120/80/40/20/10/5 XP, plus small
deterministic dynamic bonuses: the average opposing hand size (capped at +20),
a larger table (four or more finishers) and a round where nobody abandoned.
Every finisher earns at least the base award. Ties share place and
total XP with competition ranks (`1,2,2,4`); abandoned starters have no place or XP, and do
not reserve a rank. Spectators never receive awards. Only eligible finishers
increment completed rounds; only the winner increments wins. `playersLeft`,
`stalemate` and `expired` never award or increment counters.

The room freezes the result before departure cleanup. One immediate SQLite
transaction inserts the unique round marker/participant awards and increments
space totals arithmetically. Repeated settlement returns stored awards, without
another increment. A failure retains the same pending proposal for one-second
retries, even after the last person leaves; rematch stays blocked until resolved.
Pending UI never claims earned XP. A crash can lose an unconfirmed ephemeral
result, but not a committed credit. No hands, draw order or profile snapshots are
persisted. Generated migration `0048_nasty_kinsey_walden` adds the three Juno tables.

XP combines all channels in one space, never other spaces/instances. Channel
deletion sets the history channel FK to null; space deletion cascades history and
totals. Leaving/kicking hides the member without deleting their progression;
rejoining the same account restores visibility. `tombstoneUser` explicitly erases
personal stats/participant rows, retaining the nonpersonal round key. Native
accounts keep their original IDs and progression through the standalone upgrade.
The retired identity-merge transaction, event listener and pending-award redirects
are removed. Each frozen starter receives only their own award; retries retain
the original winner and placements and never recreate erased accounts.

`GET /api/spaces/:spaceId/juno/ranking?limit=25&offset=0` requires a current human,
non-deleted, non-banned member, not voice presence. Limit is 1–50; offset is an
integer 0–1,000,000. The response is `JunoRankingPage`: `spaceId`, pagination,
`total`, current sanitized profile/nickname rows and an independent `me` summary
even off-page. Only members with credited completed rounds occupy rows. Equal
total XP shares SQL `rank()` before pagination; wins descending then user id
stabilize ties without changing rank. No-games self has rank null and zero totals.
Responses are no-store and expose no channel participation history.

Turns last 45 seconds. Expiry draws one and passes, or only passes if the player
already drew. Responses carry `remainingMs`; the client anchors it to its local
receipt time so client/server clock skew does not affect the countdown. The
server alone decides expiry and checks it before commands as well as in its tick.

## Transport and privacy

GET and POST `/api/channels/:channelId/juno` require a valid account, actual space
membership, VIEW_CHANNEL and CONNECT, the same current voice room and an open
voice-owning socket. Bots are refused. Self/moderator mute and deafen do not
block a silent card game. Actor identity is the authenticated row on the channel's
instance, never a client-supplied user or home id. Replies use `Cache-Control:
no-store`.

GET returns `{revision, game}`. A game view contains phase, host, public player
names/counts, top card, color, direction, turn, remaining time, last public move,
result and **only the viewer's hand**. Optional `scoreboard` has the round id,
`pending|credited|unranked` status and final standings (`place`, count, XP, outcome).
Human people include current sanitized profiles and space nicknames, not demo identities.
Spectators receive `hand: []`. Neither the
draw order nor opponent hands are serialized. Cards use opaque random ids.

State/command clients declare `?memory=1`, optionally with `intoxicated=1` (which
requires memory), `pizza=1` (which requires both), `monarch=1` (which requires
all three), `zika=1` (which requires all four) and `galinhauves=1` (which
requires all five), plus independent `?six=1`
for six-seat tables, `?stacking=1` for stack-capable UI and `?duos=1` for duos UI.
All accept only exact `1`; duplicates/unknown keys are invalid. Snapshots advertise root
`supportsMemory`/`supportsIntoxicated`/`supportsPizza`/`supportsMonarch`/`supportsZika`/`supportsGalinhauves`/`supportsSix`/`supportsStacking`/`supportsDuos: true`.
Seated humans refresh their declarations in the lobby;
at start every human must support it to freeze `memoryEnabled: true`. Computers
support them internally. `intoxicatedEnabled` additionally requires every human
to declare that capability; `pizzaEnabled` additionally requires all humans to
declare pizza. Mixed cohorts use their supported 108/109/110-card deck;
later declarations cannot change an active deck. Rematch creates a fresh lobby.
Older hosts ignore the query; ranking URLs are unchanged. GET query variants
share the same existing 1000/minute/address read budget.

Enhanced-round viewers missing any enabled support receive 409 `juno_update_required` with
no view, even if omitting the query or spectating. Normal authentication/access
gates run before compatibility. Existing `leave` remains allowed. A masked
viewer receives `hand: []`, `maskedHand: {id}[]` in stable hand order and null
`topCard`, `color`, `drawnCardId`. Other viewers retain ordinary projections;
computer hands are never returned. Client update-required errors clear cached
private state, and old unmasked reads cannot replace a newer masked revision.
The rule does not erase previously seen cards or prevent memory/collusion.

The new client probes GET with all six flags and may fall back to duos,
then stacking, then six, then pizza, then intoxicated, then memory-only, at most
five times on exact 400 `invalid_body` from an old host, within the same auth/session boundary. A table with more than
four seats answers 409 `juno_update_required` to readers and mutators that did
not declare `six=1`, so an older layout never silently omits two opponents.
Growing beyond four seats additionally requires every seated human to have
declared `six=1`: the server tracks lobby declarations per client generation
and refuses the fifth seat or bot while anyone seated predates six support.
Later polls and POSTs use confirmed support from the existing scoped snapshot;
reconnect/scope reset renegotiates. Compatibility never retries a mutation.

POST accepts `{type:'create'}` or a command with `gameId` and expected `revision`:
`join`, `leave`, `start`, `rematch`, `draw`, `pass`, `announce`, `addBot`, `removeBot`
(`botId` required), or `play` (`cardId`, optional
wild `color`, optional `announce`), plus `report` (`targetUserId`, `opportunityId`
required). The reporter is the authenticated host-instance identity, never a
submitted id. Optional `supportsReports` gates this action; `reportOpportunities`
contain public `id`, `targetUserId` and server-derived `remainingMs` only. Expected
revision and the unique miss id reject stale/duplicate reports; no mutation is
retried automatically. Confirmed `lastMove.type: 'report'` names reporter `userId`,
accused `targetUserId` and actual drawn `amount` (existing deck scarcity rules
apply). Schemas bound ids, revisions, colors and
payload size (2 KiB). All state changes are synchronous; stale commands get 409
`juno_stale`, never an automatic mutation retry. `leave` is not turn-bound:
the confirmation stays open across moves and submits the revision when it
opened. The matching game accepts any revision between the caller taking their
current seat and the latest state. An old game or seat cannot be left by a delayed click.
Only the host starts/rematches;
a new lobby keeps only that host, requiring everyone else to join explicitly.
Late joiners can spectate a running/finished round but cannot take a seat.

### Built-in computer opponents

`supportsBots` and `supportsAnnounce` are optional per-view capability flags.
Computer seats are ephemeral `computer: 1|2|3|4|5` people with server-generated ids,
not platform accounts, voice seats or external AI. Only the human host may add/
remove them, only in the lobby; capacity remains six (up to five `computer: 1–5`
bots with one human host). An absent capability on an
old host hides bot management; the JUNO button uses legacy play.announce there.
Current human auth/voice/permissions gates are unchanged.
On older hosts without `supportsReports`, clients hide reporting and show that
host's legacy automatic-penalty rule. Reports do not change computer decisions,
private-hand projection, practice eligibility or settlement.

The existing one-second room sweep paces computers (at least 900ms, at most one
action per sweep), reusing the ordinary engine. Their strategy receives only
their hand, public top/color and own drawn-card restriction, never other hands or
draw order. Computer ids can neither submit human commands nor read their hand.
Only humans can inherit hosting; the last human leaving removes the table.

Any computer starter freezes `practice: true`. Results keep placements/counts but
zero XP and unranked status for everybody, without invoking persistence or adding
wins/completed-round counters. Human-only progression is unchanged. The separate
settlement boundary also refuses to credit computer proposals defensively.

### Match options

The lobby carries `{specials: true, stacking: false, mode: 'single'}` by default. Only the host
may change it, only in the lobby, through a host-only `options` command naming
at least one of `specials`/`stacking`/`mode`; the snapshot advertises root
`supportsOptions: true` and every game view carries the frozen `options`.
New `supportsOptions`-less hosts never see the controls and keep classic
behavior. A rematch keeps the lobby choice; starting freezes a copy into the
round, so mid-round `options` are refused and later declarations cannot change
an active deck. Switching to `duos` with more than four seated is refused;
a duo table caps at four seats (`juno_table_full` past that).

With `specials` off the round always uses the classic 108-card deck, regardless
of client support; the rare memory/intoxicated/pizza cards never appear.

With `stacking` on, a played +2/+4 adds its amount to the pending `stackDraw`
instead of drawing for the next player, who keeps the turn order. While a stack
is pending, only +2/+4 continuations (any color, no +4 restriction) or the full
take-draw are legal; passing, ordinary plays, color picks and pizza plays are
refused, while JUNO calls stay available. A stacking +2 sets the active color
to its own; a stacking +4 keeps the current color unless a new one is named.
A player without +2/+4 takes the pile at once, with no draw to fish for an answer
and no drawn-card continuation: only cards already in hand can answer a pile. Emptying the hand on a
stacking play wins immediately and clears the stack. Timeouts draw the pending
total for the victim instead of a single card. Computers stack when able and
take the pile otherwise. Mixed cohorts play classic: starting requires every
seated human on a stacking-capable client, otherwise the round freezes without
it. Stacking rounds answer readers and mutators without that support with 409
`juno_update_required`. The public view exposes only the integer `stackDraw`;
the client highlights just +2/+4 and renders a pulsing neon "+N" overlay with
`mix-blend-mode: screen` supplier digits, static under reduced motion.
When a confirmed stack take draws multiple cards, the client briefly
pulses the number actually drawn with the player's name, even if `stackDraw`
was cleared in the same snapshot. A timeout needs a +2/+4 on top of the discard
to distinguish it from a Memory penalty. This uses the existing view and does
not delay play.

### Duos mode

With `mode: 'duo'` the lobby caps at four seats and the round plays 2v2:
seating order fixes the teams ([0,1] vs [2,3]), shown as Dupla A/B badges in
the lobby, on seats and in results. Each player sees the partner's whole hand
face-up at the partner's seat (`partnerHand`), with read-only horizontal scrolling
for large hands. Pizza uses the same departure/arrival timing for both visible
hands; nothing else about privacy
changes — opponents still see backs, masked/cursed views keep opaque slots,
and bots never report. A duo round needs exactly four seated players to start;
leaving mid-round keeps the team playing solo and abandons the leaver as usual.

The round ends on the first empty hand like always, but the win belongs to the
team: both teammates are credited place 1 with the winner's full dynamic XP
(incrementing wins and completed rounds for both), while the other team's
finishers both take place 2, with their usual individual XP bonus.
Abandoned starters keep their frozen team label but no
place or XP. Mixed cohorts play single: starting requires every seated human on
a duos-capable client (`?duos=1`, six negotiations and under), otherwise the
round freezes as classic single. Duo rounds answer readers and mutators without
that support with 409 `juno_update_required`. The `juno_round_participants`
row stores the frozen `team` (1|2|null) next to place/XP so credited standings
survive restarts. Settlement validates the proposal against the original
four-seat order. Practice tables show team places but award no XP or wins.

After changes, `juno_updated {channelId}` travels through existing
VIEW_CHANNEL-filtered `sendToChannel`. This is a non-secret invalidation, not a
private hand broadcast. Only clients in that voice session fetch their private
view; other channel viewers ignore it. Action replies update the actor directly.
The client rejects old request generations, old revisions and responses for
previous accounts/rooms. Visible pages refresh on entry, opening the game,
presenting the table and becoming visible again. The safety timer waits five
seconds for a seated player or a presented table, and 30 seconds for a passive
voice session. An acknowledged read or command reply can satisfy the timer;
hidden pages do not poll. Invalidation reads remain immediate (subject to
single-flight and cooldown) so a passive listener can still hear live cues.
`ready.supportsJuno` gates support per origin;
reconnect ready invalidates the previous snapshot, including after server restart.
Logout and voice room changes discard private client state. Ranking reads are
separately account/origin/space scoped, generation guarded and refreshed on entry
or confirmed settlement. Permission loss clears cached ranking. An old host's
404 means unavailable, not a fabricated empty ranking or earned XP.

State reads are single-flight per session. Invalidations received during a read
collapse into one trailing refresh; concurrent polls reuse the in-flight read.
A transient HTTP/network error retains the last confirmed table and hand, with
mutation controls disabled until a successful refresh. A current 401/403/404 still
clears inaccessible private state. A 429 respects the existing numeric Retry-After:
polls, invalidations, manual retries, ranking reads and commands pause until the
deadline, then one state refresh runs. Failed commands are never replayed. Account,
origin, channel changes and reconnect-ready invalidate reads and cancel recovery.

Per-account budgets: five creates/minute and 60 commands/minute, in addition to
the unchanged global HTTP address budget. State GETs instead use a separate bounded
1000/minute/address route budget, so six players plus six spectators behind one
NAT can follow 60 moves/minute and their 12 fallback polls each (864 reads) without
spending the ordinary HTTP budget. Auth, voice and permission gates are unchanged;
ranking and POST command routes retain their existing limits. At most 1,000 tables. Lobby/result
idle expiry is 15 minutes; a running round has an absolute two-hour limit.

## Voice lifecycle and UI

The registry reuses current voice rooms and permission checks; it does not own
a second voice state. A short signaling disconnect retains the seat through the
existing 60-second grace. Leaving/moving/disconnection past grace or revoked
membership/VIEW_CHANNEL/CONNECT removes the player on the next sweep or read/action.
Their cards return to the shuffled draw pile, and turn order is preserved in
both directions. The first remaining player inherits hosting. Below two players
a running round finishes without a winner. The last player leaving removes the
table, except a pending settlement retained for retry; server restart loses active
tables, not committed XP.

**Games** in the voice sidebar, desktop mosaic controls and mobile call controls
opens the same glass game picker (currently Juno only), not the table directly.
Opening/canceling the picker never creates/joins/leaves a game or changes the
focused participant/table. Choosing Juno opens its existing lobby/table in the
connected voice channel, even when viewing another text channel or DM; on mobile
it uses the existing `voice-full` screen without duplicating the top stack entry.
The picker validates account, origin, channel, per-origin identity and connection
before selection and dismisses if that context changes. It contains keyboard
focus, returns focus to the launcher on close, and consumes Escape without exiting
the voice fullscreen view. It reuses the shared Modal fullscreen portal.
While a table exists,
the shared voice mosaic includes its native tile; focusing it shows the table
with the existing participant strip. Returning to the mosaic is not leaving the
game. Leaving a game asks for confirmation and never disconnects voice. Wild
color choice is explicit, keyboard reachable and canceled by Escape. Legal cards
are highlighted. Active color/direction have accessible names and tooltips.
The hand scrolls horizontally; lobby, game and result fit the actual call mosaic
without vertical scrolling. Size-container queries adapt to width AND height,
including interface scaling, the real MainContent/MobileVoiceFullScreen chrome
and participant strip. Very short focused games compact/hide the strip without
changing voice state; ranking/rules scroll only in their own bounded panels.
Avatar and aura share one center/geometry, overriding image max-width shrinkage.
Active-player halo, next-player marker and timer replace narrative turn hints;
screen-reader announcements remain. Empty seats use a plus action rather than
visible placeholder text. Host clicks add/remove computers directly in the lobby.
The supplied 720:1056 card art maps coral/amber/mint/sky to red/yellow/green/blue
without changing wire enums or card ids. Opponent fans show only backs (at most
10 images; the exact count stays visible). Cards and the flour overlay offer a
288px WebP candidate for their small rendered slots and keep the original
720px candidate for high-density/zoomed rendering and as the unsized fallback.
Only a face already allowed to render gets a candidate URL. The originals,
animations and music are unchanged; `node scripts/gen-juno-compact.mjs`
regenerates the candidates and their separate provenance manifest.
The single cosmic background keeps
all four colored corners on narrow screens. Localized real buttons retain rounded
green/cyan gradients, borders and focus/disabled states without depending on
background artwork loading. The game palette is scoped to Juno, not app chrome.
Stable optional lastMove.id keys drive short confirmed play/draw/special/JUNO
effects; polls and initial mounts do not replay them. The JUNO logo flies from
the actual announcing avatar center, using interface-scale-aware geometry.
Effects are pointer-transparent and expire; reduced motion removes travel/pulsing
while keeping static feedback. Confirmed JUNO announcements use the supplied
neon cue, never sound capture or synthesized voice (see sounds.md).
The memory curse uses identical neutral fog placeholders, not CSS-blurred fronts:
no face URLs, color labels or legality highlights remain in the affected hand.
All slots have localized “hidden card N” labels and equal selection behavior;
draw/pass are disabled/hidden. A brief violet/cyan arrival settles into static
fog, with no geometry changes; reduced motion skips arrival. Confirmed misses
show localized actual-amount feedback without exposing the selected card.
`JunoSounds`, owned once by `JunoSession` even while minimized, plays the supplied
16 neon effects and supplied `juno_memory.ogg`/`juno_intoxicated.ogg` for confirmed
moves (see sounds.md).
It reuses the existing effects slider/global SFX gain and output device; local
selection/button/error/turn cues never alter commands or notify opponents. Initial
reads, same-id polls and reconnect do not replay history; victory/defeat apply
only to a live finish for seated players. Source lanes and pending loads are
bounded and canceled on silence, scope/access loss or disconnect.
No LiveKit/microphone publication or additional audio bus is involved.
The settings gear beside the logo opens personal controls in every phase. UI
language defaults to Automatic (following Veyvox); an explicit choice affects
only Juno table/tile/rules/results/ranking/settings and their formatting/errors.
It does not change app chrome, HTML language, desktop language or app preference.
Dubbing/card text separately defaults to Automatic and resolves against real
editions for that UI language, falling back to pt-BR. Only pt-BR is supplied, so
both Automatic and explicit Portuguese use the original memory artwork/clip for
every interface language. `JUNO_DUBBINGS` is the single actual-edition boundary.

`backspace-juno-preferences` persists just language, dubbing choice and two
0–100 volumes; default controls are 100%. Invalid values normalize safely and
blocked storage leaves in-memory controls usable. These settings never mutate
game commands, voice preferences or private snapshots. The modal contains only
headings/labels/controls (the user removed explanatory paragraphs), with an
exceptional music retry when browser/output failure needs a gesture. It traps
keyboard focus, consumes Escape and returns focus to the gear without changing
the game/fullscreen state. Turns continue while it is open.

Music is the unchanged user-supplied `music/charting-the-dark.mp3`, streamed
through AudioManager's existing output/limiter, not the short-cue buffer cache.
It loops only while the actual full table is the main visible, focused view.
Intersection-observed, token-owned view leases live in the existing transient
Juno store, not a second navigation store; mobile additionally exposes the real
settled top-screen visibility from MobileScreenStack. Mosaic tiles, chat/DM,
other focused media, covered/animating mobile screens, global modals, hidden/
blurred/minimized windows, zero volume, deafen, disconnect/access loss and scope
changes pause it. The game's own settings, rules and ranking remain eligible.
The independently owned soundboard, screen-share setup and incoming-call overlays
also pause it, even when `ui.activeModal` is empty; their existing stores are
observed directly without introducing a shared overlay registry.
Returning to the same voice target resumes its in-memory position with one loop;
account/origin/channel exit disposes media and position. Ordinary microphone mute
does not suppress local playback. Nothing is published into voice or streams.

Music gain is `0.20 * musicPercent/100 * outputPercent/100` before the master
bus; music does not use the global SFX slider. Effects gain multiplies the
existing `getSfxVolume()` by the local effects percentage. Both change live
without replay/restart, and zero/deafen cancels pending effects. The music player
keeps delayed starts at zero gain until revalidated and contains output/autoplay
failure. A suspended pre-gesture context displays a retry rather than hanging
silently on resume. No forced autoplay, OS volume or global audio-setting change.
After a media-resource error, gesture retry invokes `load()` on the same routed
element before playing, invalidating pending starts so a transient HTTP failure
can recover without a second stream or hidden playback.
Eligible opponent seats add a separate accessible hammer report button, never
replace the real profile action. Its striking base aligns with the avatar center;
the target and remaining deadline remain accessible without a visible countdown.
Disconnected/pending/expired controls are disabled; the server remains the deadline
authority. Persistent seat anchors and fixed fan space keep cards, avatars, piles
and the own hand stationary across opportunities, confirmations and effect cleanup.
Cards are never temporarily hidden by a report effect; existing responsive hiding
in compact layouts remains. Confirmed positive-amount reports replay the supplied
transparent hammer and a short flash/ring/12 particles above the accused seat,
without a card flight or central +2 overlay. Only new confirmed ids animate; the
report effect expires after 1.05 seconds and is hidden with reduced motion. Exact
counts and the localized confirmation naming both players/actual amount remain.
Compact height-aware rows retain reachable controls without pausing the game.
Winner-only victory, neutral other-player results, pending credit and space
ranking compose inside the same table. Ranking/back/mosaic never send game moves.
Copy and
stable `juno_*` errors ship in all five languages under voice/errors catalogs.

## Validation

Engine tests include special cards, draw/pass, announcement, deck recycle,
conservation across randomized rounds, private projections, stale commands,
capacity, host succession and timeout/departure/idle cleanup. Route tests cover
auth, membership, permissions, live voice, bots and schema refusals. Store/UI
tests cover origin routing, response races, reset, concurrent submissions,
spectators, wild selection, minimizing without leaving and picker navigation,
session invalidation, focus/keyboard behavior and side-effect-free cancellation.
Reporting tests cover no automatic draw, 9,999/10,000ms boundaries without ticks,
out-of-turn/self/spectator/computer reports, concurrent/old ids, multiple windows,
conservation/recycling, unchanged turn/drawn restrictions, departure/immediate
victory/XP stability, receipt-anchored countdowns and older hosts.

`test/juno-e2e.test.ts` boots the actual server against unique temporary storage,
opens seven authenticated WS voice sessions, and plays a complete four-player
round with a spectator while checking private-hand isolation, then a complete
six-player round with places 1–6 and dynamic XP, then a second voice
channel, restart durability and independent space. Native progression suites
verify authenticated identities and separate space totals. SQLite suites cover
rollback/retry, duplicate credits, paging/ties, erasure and upgrades.
It tests real game
HTTP/WS and signaling, **not** LiveKit media or a four-device call. Browser visual
checks use the actual React table with controlled fixture state; they are not
evidence of a live media session. Acceptance details are in the Juno progress
ledger under `docs/superpowers/plans/`.
## Temporary refusal

Action/create refusals retain `rate_limited` and report actual remaining
`retryAfter` seconds/`Retry-After`; quota values are unchanged. Ordinary read
quotas are verified-account scoped, separate from early address flood admission.
