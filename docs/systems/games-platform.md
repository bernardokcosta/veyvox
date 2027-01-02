# Games

A game is a package that an admin installs. People play it in a voice channel, together with whoever sits
in the call. This document is for somebody who writes a game, and for somebody who works on the part of
Veyvox that runs games.

- To write a game: start with "What a game is". Everything a game can call, send and hear is described here,
  and the page of a game has types to copy:
  [`veyvox.d.ts`](../../crates/server/src/http/game_pages/veyvox.d.ts).
- To see a whole one: [the arena](../../examples/games/arena/README.md), a shooter in 3D for up to 16 people. Every call
  for games in real time is in it, and it can be tried in a browser without Veyvox.
- To work on Veyvox: the table at the end says where the code is.

There is one API, with one version. A game for another one is not installed
([0011](../decisions/0011-one-games-api.md)).

## The parts

```mermaid
flowchart LR
  page["the page of the game (iframe), with veyvox.js"] -- "the bridge" --> client["the client of Veyvox"]
  client -- "HTTP: state, commands" --> server["veyvox"]
  server -- "calls" --> plugin["the server part (wasm sandbox)"]
  client -- "QUIC, or WebSocket" --> play["veyvox-play"]
  play -- "10 to 128 steps a second" --> rules["the simulation (wasm), optional"]
  server -- "opens and closes rooms" --> play
```

| Part of a game | Runs | Needed |
|---|---|---|
| Server part | in a sandbox of the server | yes. It has the rooms and the rules |
| Page | in an iframe of each player: in the browser, in the [engine](#in-the-app-for-computers) of the app for computers, or in a web view on Android | yes |
| Simulation | in `veyvox-play`, 10 to 128 steps a second | no. Only for games in real time |

A game of cards needs only the first two. A game in which people run around needs real-time messages
(`realtime.data`) and a simulation: then the server has the match, and no player's computer is the host.

## What a game is

A **manifest** (JSON at a web address) and a **bundle** (a `.tar.gz` that the manifest names).

```json
{
  "api": 1,
  "id": "tag",
  "name": "Tag",
  "version": "1.0.0",
  "description": "Run away from the others.",
  "author": "Alice",
  "license": "MIT",
  "minPlayers": 2,
  "maxPlayers": 8,
  "permissions": ["voice.presence", "profiles.read", "realtime.data"],
  "capabilities": { "ranking": false, "bots": false },
  "entry": {
    "server": "server/main.mjs",
    "client": "web/index.html",
    "icon": "web/icon.png",
    "cover": "web/cover.png"
  },
  "simulation": { "module": "server/rules.wasm", "ticksPerSecond": 64 },
  "bundle": {
    "url": "https://games.example.com/tag-1.0.0.tar.gz",
    "sha256": "<64 hex digits>",
    "sizeBytes": 1048576
  }
}
```

### Manifest

| Field | Rule |
|---|---|
| `api` | `1`. Anything else, or nothing, is refused |
| `id` | 2 to 32 of `a-z`, `0-9` and `-`, not `-` first. It never changes: rooms, rankings and files are kept under it |
| `name`, `description`, `author`, `license` | up to 64, 500, 100 and 64 characters |
| `version` | SemVer. An update has to be a newer one |
| `homepage` | optional, `http` or `https` |
| `minPlayers`, `maxPlayers` | whole numbers from 1 |
| `permissions` | see below. Needed, and may be empty. One that the server does not know is refused |
| `capabilities` | `ranking`, `bots`: what Veyvox shows and offers for the game |
| `bundle` | address, SHA-256 and exact size, at most 512 MiB |
| `entry` | paths in the bundle, without `..`, `\` and `:` |
| `simulation` | optional: `module`, a path like those in `entry`, and `ticksPerSecond`, 10 to 128. Needs `realtime.data` |
| `signature` | optional, see "Signature" |

A manifest has at most 512,000 bytes.

### Permissions

A game declares what it uses, and an admin sees the list before installing. A call that needs a permission
the manifest does not name throws.

| Permission | Allows |
|---|---|
| `voice.presence` | `host.isUserInVoice` |
| `profiles.read` | `host.getProfiles` |
| `ranking.read` | `host.progression.readRanking` |
| `ranking.write` | `host.progression.settleRound` |
| `realtime.data` | messages between the players in real time, and the simulation |

### Bundle

A `.tar.gz` of at most 512 MiB, packed and unpacked, with at most 10,000 files. Links, special files and
names that lead out of the package are refused.

- **Only the folder `web/` can be read by browsers.** The page starts at `web/index.html`. The server part and
  the simulation belong outside of it.
- The files of a version are cached for good, except HTML. A changed file needs a new version.
- `web/veyvox.js` is the one of the server, whatever the package has there. Leave it out of what you bundle, or
  name it as external.
- The icon and the cover are read from the paths in `entry`.

### Signature

Ed25519 over `<id>\n<version>\n<sha256 of the bundle, lower case>`:

```js
import crypto from 'node:crypto';

const { privateKey, publicKey } = crypto.generateKeyPairSync('ed25519'); // once; keep the private key
const signature = {
  publicKey: publicKey.export({ format: 'der', type: 'spki' }).toString('base64'),
  value: crypto.sign(null, Buffer.from(`${id}\n${version}\n${sha256}`), privateKey).toString('base64'),
};
```

- A game without a signature can be installed. The admin sees that it has none.
- A wrong signature is always refused.
- The key of the first signed version is remembered. From then on the server takes only versions with that key,
  so whoever takes over the web address of a game cannot change what servers run. There is no way to
  change the key, except to remove the game and install it again.

## Installing and updating

Admins do this in the settings of the instance, under Games. The routes are in [api.md](api.md#games).

1. **Look.** `POST /admin/games/preview` reads the manifest and answers what the game is and asks for, and
   the hash of the manifest. Nothing is stored.
2. **Install.** `POST /admin/games` with the hash. If the manifest is
   another one by now, it refuses with `game_manifest_changed`: the admin gets what they saw.
3. The bundle is loaded, compared with its size and SHA-256, and unpacked next to its place. The server part
   is started once, to see that it works. Only then the game is there. A failure leaves nothing behind and says
   why in `details.reason`.

Manifests and bundles come from public addresses only, so an address cannot be used to reach something inside
the operator's network. Authors who try a game on their own computer set `GAMES_FROM_THIS_MACHINE=true`.

**Updates.** The server looks every 6 hours at the manifests of the games that update themselves; an admin can
also ask for it.

| | |
|---|---|
| Rooms that are open | go on with their version. New rooms get the new one |
| The new version asks for more `permissions` | it waits until an admin agrees, and the old one goes on |
| The update fails | the old version stays, and the list says why |
| `POST /admin/games/:gameId/rollback` | back to the version before, once. The game does not update itself any more then |

A version is deleted when it is neither the active one nor the one before and its last room is over.

**Where people can play.** An admin turns a game on or off for the instance, and says whether spaces have it by
default. In each space, somebody with `MANAGE_SPACE` can decide otherwise.

**Removing** a game ends its rooms and deletes its files. Results and rankings stay, and are there again if it is
installed again.

**A game for an older Veyvox** that was installed before an update of the server stays in the list with the reason, and
nobody can start it. It is played again after its own update, which the server looks for like any other.

**The first games.** A new instance installs Juno and Jolf. `DEFAULT_JUNO_MANIFEST_URL` and
`DEFAULT_JOLF_MANIFEST_URL` name other addresses; an empty value installs none. A game that an admin removed does
not come back.

## The server part

One program per game and version. It has the rooms, checks the moves and says what each player sees. It is
started with its first room and stopped 60 seconds after its last one is over, so **nothing outside of a room is
kept**.

### In JavaScript

`entry.server` is one ES module (`.mjs` or `.js`) that exports `createGamePlugin(host)`:

```js
export function createGamePlugin(host) {
  const rooms = new Map();
  const summary = (room) => ({
    roomId: room.id, gameId: host.gameId, version: host.version, phase: 'lobby',
    playerCount: room.players.size, maxPlayers: 8, hostId: room.hostId, hostName: null,
  });

  return {
    createRoom(channelId, userId) {
      const room = { id: crypto.randomUUID(), channelId, hostId: userId, players: new Set([userId]) };
      rooms.set(room.id, room);
      return { roomId: room.id, result: { joined: true } };
    },
    getState(roomId) {
      return { players: [...rooms.get(roomId).players] };
    },
    handleCommand(roomId, channelId, userId, body) {
      const room = rooms.get(roomId);
      if (body.type === 'leave') {
        room.players.delete(userId);
        if (room.players.size === 0) rooms.delete(roomId);
      } else if (body.type === 'join') {
        room.players.add(userId);
      } else {
        throw new Error('validation_failed');
      }
      host.notifyChannel(channelId, roomId, true);
      return { ok: true };
    },
    listRooms(channelId) {
      return [...rooms.values()].filter((room) => room.channelId === channelId).map(summary);
    },
    tick() {},
    dispose() {},
  };
}
```

It runs in Boa, a JavaScript engine that is compiled to WebAssembly itself (`crates/game-js`). There are the
objects of the language, `console` (into the log of the server), `crypto.getRandomValues` and
`crypto.randomUUID`. There is no Node, no `fetch`, no timer and no other module: bundle everything into one
file. Calls to `host` answer at once. A method may return a promise, if that promise needs nothing from outside to
settle.

Compiling the engine takes seconds after an update of Veyvox. The server does it in the background when it starts, if a
game in JavaScript is installed and not switched off, so that the first room does not wait for it.

### In WebAssembly

`entry.server` may be a `.wasm` file: a WASI command program that reads its standard input and
writes to its standard output. Any language that compiles to `wasm32-wasip1` will do. It is faster than
JavaScript, which matters for bots that think.

Each message is four bytes of length (little endian), then JSON of at most 4 MiB:

| Message | |
|---|---|
| `{"type": "call", "method", "args"}` | somebody wants something of the other side |
| `{"type": "return", "value"}` | the answer |
| `{"type": "throw", "name", "message"}` | the answer if it went wrong |

- The first call is `start` with `[{gameId, version}]`. The others are the methods below.
- The server calls one method at a time. While the game works on it, the game may call the methods of the host the
  same way, and gets an answer before anything else.
- Writing without being asked ends the program. So does reading on instead of answering.
- The program ends when its input ends.
- What it writes to standard error goes to the log of the server.
- It has a clock and random numbers. Files, network, arguments and environment are not there.

### What the game has to do

| Method | |
|---|---|
| `createRoom(channelId, userId, body, query)` | opens a room: `{roomId, result, simulation?}`. `result` goes to who asked, `simulation` to the simulation |
| `getState(roomId, channelId, userId, query)` | what this person may see. **Never send one player the secrets of another** |
| `handleCommand(roomId, channelId, userId, body, query)` | a move, or anything else somebody does |
| `listRooms(channelId)` | the open rooms: `{roomId, gameId, version, phase, playerCount, maxPlayers, hostId, hostName}`; `phase` is `lobby`, `playing` or `finished` |
| `tick()` | called every second: clocks, bots, rooms that nobody uses |
| `dispose()` | the last call |
| `hasActiveRooms()` | optional |
| `handleSimulation(roomId, channelId, message)` | optional: what the simulation said |

`body` and `query` come from the page of the game and can be anything. The server only makes sure who `userId`
is, that they sit in the call and that the room is one of that channel.

An error whose message is one of the codes of the server (`crates/protocol/src/error_codes.rs`) reaches the page as
that code. Every other error is `internal_error` for the page, and stands in the log. What the rules of the game do not
allow ("not your turn") is no error: say so in the answer of `handleCommand`, in words of the game.

The types of the manifest, the host and these methods are in
[`server.d.ts`](../../crates/server/src/http/game_pages/server.d.ts).

### What the game can ask

| Method of `host` | Permission |
|---|---|
| `gameId`, `version` | |
| `getChannelSpaceId(channelId)` | |
| `notifyChannel(channelId, roomId, roomListChanged?)`: whoever sees the channel gets `game_updated`, and the pages read the state again | |
| `log.info`, `log.warn`, `log.error` `(message, details?)` | |
| `isUserInVoice(channelId, userId)` | `voice.presence` |
| `getProfiles(spaceId, userIds)`: `{userId, username, displayName, nickname, avatarUrl, avatarColor}` by id | `profiles.read` |
| `progression.readRanking(spaceId, userId, {limit, offset})`: see [Ranking](#ranking) | `ranking.read` |
| `progression.settleRound(round)`: see [Ranking](#ranking) | `ranking.write` |
| `tellSimulation(roomId, message)` | `realtime.data`, and a simulation in the manifest |

### Limits

| | |
|---|---|
| Memory | 128 MiB (`GAMES_PLUGIN_MEMORY_MB`, at least 32) |
| Start | 20 s |
| A call | 5 s; `tick` 30 s; `dispose` 1 s |
| Calls that wait | 32 |
| Body of a request to a game | 8 KiB |
| Log | 20 lines for each call, 1,000 bytes each |

A program that takes too long, needs too much memory or breaks is ended. Its rooms are gone, and requests that
wait for it get `game_crashed`. Nothing else on the server notices. It may start again after one second, then after
four, and so on. After three crashes in 10 minutes the game stays off until an admin turns it off and on, updates it
or goes back a version.

## Rooms

A room belongs to one voice channel. A channel can have several, also of different games.

**Who plays.** A person who sits in the call of that channel. Everybody else is refused: with `game_voice_required`,
or `channel_not_found` if they may not enter the channel, and a bot with `forbidden`. Looking on is up to the game:
whoever sits in the call can ask for the state of a room.

**From beginning to end:**

1. `POST /channels/:id/games/:gameId/rooms` calls `createRoom` and answers `{roomId, version, result}`.
2. The page asks for the state (`veyvox.state`) and sends moves (`veyvox.command`).
3. The game calls `notifyChannel` when something changed. Everybody who sees the channel gets `game_updated`,
   and the pages ask again. The event says only that something changed, since each player may see something else.
4. The room is over when the game does not name it in `listRooms` any more. The server looks every second.

A person can open 5 rooms at once and then 5 a minute, and send 60 commands at once and then one a second. What is
faster than that belongs into real-time messages.

**Who is in a game** is seen from outside of the call, like who shares a screen. The client says in `voice_status`
which room it has open. The server passes it on only if that room is open in that call, and adds the name of the
game. It ends when the person leaves the room or the call, or the room is over.

**On the screen.** The call has a list of the games of the space. An open room is a tile in the call with a button to
join, and nobody loads or hears a game before they press it. A minimized game stays loaded and goes on. If the
connection of the call breaks, the page of the game stays for up to 60 seconds, so that a match survives it.

## The page

The page of a game is an ordinary page with HTML, CSS, scripts, WebGL or WebGPU. It talks to Veyvox through one
module, which the server puts into its folder:

```js
import { open } from './veyvox.js';

const veyvox = await open();
if (!veyvox) throw new Error('This page is for Veyvox.'); // it was opened by itself

const draw = async () => show(await veyvox.state());
veyvox.on('changed', draw);
await draw();
button.onclick = () => veyvox.command({ type: 'join' });
```

The types are in [`veyvox.d.ts`](../../crates/server/src/http/game_pages/veyvox.d.ts). What the module and the app say
to each other is between them and changes without notice, so a game must not send such messages itself. The app
and the server have to fit: if the server is newer, the person is asked to update the app.

`open()` answers as soon as the app heard the page, and gives `null` if the page was opened by itself. Inside a page that is not
Veyvox nobody answers, and it waits. A module that is not beside the page, such as one of a bundler, finds the file with
`import(new URL('./veyvox.js', document.baseURI).href)`. The address of the page ends in `?r=<room>`; take the room from
`veyvox.room`, not from there.

`veyvox` has `game`, `room`, `user`, `locale` and `reducedMotion`. `on` returns a function that takes the listener
away again.

### State and moves

| | |
|---|---|
| `state(query?)` | what `getState` says to this player |
| `command(body, query?)` | `handleCommand` |
| `ranking({limit, offset}?)` | the [ranking](#ranking) of the space |
| `on('changed', …)` | `notifyChannel` was called, or the app was away from the server and may have missed it: ask for the state again |
| `leave()`, `minimize()` | leaves the room; shows the call and goes on |

A refusal is a `VeyvoxError` with the `code` and the `status` of the server. What a game can do something about:

| `code` | |
|---|---|
| `game_room_not_found` | the room is gone. `leave()` |
| `game_voice_required` | this person is not in the call, or not yet |
| `game_crashed` | the server part stopped. It starts again by itself: ask again in a moment |
| `game_disabled` | somebody turned the game off in this space |
| `unreachable` | the server did not answer. The status is 0, and `changed` comes when it is there again |

An answer takes up to 5 s, which is what the server part has for a call. Veyvox makes the request with the account of the
person. The page names neither the room nor the person, so it cannot act in another room or for somebody else.

### Files of the game

`fetch`, `import` and `new Image()` get every file below `web/`: models, textures, sounds, WebAssembly. Nothing else can be
reached. Use paths from the page (`./models/map.glb`).

- `WebAssembly.instantiateStreaming(fetch('./rules.wasm'))` works.
- **Workers** have to come from a `blob:`, because the page has no origin. One line is enough, and the rest can be in
  a file: `new Worker(URL.createObjectURL(new Blob([\`import "\${new URL('./worker.js', location.href)}"\`], { type: 'text/javascript' })), { type: 'module' })`.
- There is no memory shared between threads (`crossOriginIsolated` is false).

### Storage

`storage.get(key)`, `storage.set(key, value)` and `storage.remove(key)` answer at once. Keys have up to 128 characters,
values up to 32 KiB, and everything together 1 MiB; `set` throws a `RangeError` otherwise. It is kept **in this browser or app only**, for settings of the
game. The page has no `localStorage` of its own, because it has no origin. Whatever must be the same for everybody
belongs into the server part, as long as the room is open.

### Sound

A game plays through Veyvox, so the volume, the chosen speaker and "deafened" also count for it.

| | |
|---|---|
| `sounds.play(file, {volume}?)` | a file of the bundle: `.ogg`, `.mp3`, `.wav` or `.webm` |
| `sounds.make(id, wav)`, `sounds.playMade(id, {volume}?)` | a WAV the game made: up to 1 MiB and 10 s each, 64 sounds and 120 s together. Refused with `invalid`, `too_large` or `too_many` |
| `sounds.playMusic(file, {volume, loop}?)`, `pauseMusic()`, `setMusicVolume(volume)` | pauses by itself without focus and while deafened |
| `audio`, `on('audio', …)` | `{isDeafened, volume}`, for a game with Web Audio of its own. That has the speaker of the system |

### Focus

| | |
|---|---|
| `isVisible`, `visibility`, `on('visibility', …)` | `shown`, `minimized`, `navigated` or `page_hidden`. Draw nothing while it is not visible |
| `isFocused`, `focusLostTo`, `on('focus', …)` | whether the person is with the game, and if not why: `hidden`, `window` (another window is in front), `covered` (a dialog), `reconnecting` (the call) or `deafened` |
| `locale`, `on('locale', …)` | the language of Veyvox |

- **A minimized page is 0×0 and goes on running.** Skip a canvas without a size. `requestAnimationFrame` may stop or
  not, which differs between browsers.
- Run the clock of the page in a worker. Browsers slow down the timers of a hidden page, but not the messages of a
  worker.

### Keyboard

The game gets the keyboard when it comes on the screen and when the person returns to it, unless they type or a
dialog is open. `useKeys(codes)` names the `KeyboardEvent.code`s the game uses, up to 128. Before that Veyvox does not move
the keyboard to the game by itself.

Veyvox hears no keys in a browser then, so `veyvox.js` passes them on, and push-to-talk, mute and deafen go on working.
Camera, screen share and hanging up cannot be reached from a game. All keys count as released when the game or the
window loses the keyboard. If push-to-talk is on a key of the game, the person is told once.

In a browser, `Keeper` in `crates/web/page/games.js` brings the keyboard back to the game after a click on a button of
Veyvox, a closed panel and a change of fullscreen. It does not while the person types, has a menu or dialog open,
holds the pointer, has selected text, or walks through the page with Tab.

### The mouse

The frame has `allow-pointer-lock`. A game that is steered with the mouse calls
`requestPointerLock({ unadjustedMovement: true })` **in a click**. The browser refuses it at other times.
`unadjustedMovement` gives the movement of the mouse without the acceleration of the system, which is what aiming needs.
Where it is not there the call fails, so ask again without it.

| | |
|---|---|
| Escape | the browser gives the mouse back. This cannot be prevented. Treat it as "open the menu" |
| Another window in front, in or out of fullscreen | the lock ends too |
| A panel or notice of Veyvox, a call that rings | the lock stays |

Listen to `pointerlockchange`. When the lock is gone, show "click to go on", as only a click brings it back. When
another window comes to the front, `focus` says so as well: let go of all keys then, or the player goes on walking.
Push-to-talk works while the mouse is locked. `getCoalescedEvents()` has every movement between two pictures.

### The whole screen

`present({immersive, orientation, keepAwake})` says how the game wants the screen; `orientation` is `any`, `landscape` or
`portrait`. `presentation` and `on('presentation', …)` say what is so now.

- `immersive` and `orientation` count on phones only. Veyvox always draws three buttons over the game: microphone,
  call controls, leave. The Android app does all of it ([mobile-native.md](mobile-native.md)). The browser of an
  iPhone can do neither, so only the bars of Veyvox go away there.
- `keepAwake` keeps the screen on wherever that is possible.
- On a computer a game may call `requestFullscreen()` in a click, but not while its presentation is immersive.

### In the app for computers

`crates/embed` is the program `veyvox-embed`: Chromium, through CEF and without a window. What it paints is a
picture in the window of the app, and the mouse and the keyboard go from the app to it. The page that it opens is
one of the app, with the game in the same `<iframe sandbox>` as in a browser. So a game notices nothing of it: the
module, the policy and every message are the same. Players of YouTube, Vimeo and Spotify in the chat use it too.

- **No H.264 and no AAC.** The Chromium that CEF is published with has neither. Use WebM, Ogg, Opus, MP3 or WAV. Vimeo
  has its films in nothing else, so they open in the browser.
- **Nothing is kept** by the engine, which has no profile. What a game stores is with the app, one file for each game.
- **The mouse.** Chromium does not lock the pointer without a window. `page/grab.js` gives the game its own
  `requestPointerLock()`, with the same events and `movementX`/`movementY`, and the window of the app holds the
  mouse meanwhile. On Windows the steps then come from the mouse itself (`platform::mouse`): without acceleration,
  whatever the game asked for, up to 2000 times a second, and past the thread that draws the app. Buttons that
  somebody chose for push-to-talk are heard all the same.
- **Pictures come with the screen.** The engine asks Chromium for a picture each time the screen of the window shows
  one (`embed::pace`), so `requestAnimationFrame` runs as often as that screen shows something, and a picture does not
  stand in line. macOS keeps the clock of Chromium.
- **Push-to-talk** hears the keys before the game does.
- A hidden or minimized game is not painted, and its clock goes on.
- The connection is that of `crates/game-link`: QUIC, or the WebSocket.
- If the engine fails after a minute or more, the game is opened again by itself, and otherwise when somebody asks for
  it.

How the engine comes to a computer is in [clients.md](clients.md#the-engine-for-pages).

## Real time

A game with `realtime.data` has a connection of its own to its room. It goes through `veyvox-play`, a
program that the server starts, over QUIC (WebTransport) on UDP. It has nothing to do with sound and pictures of the
call.

Two kinds of messages:

| | fast | reliable |
|---|---|---|
| For | positions, inputs: what is old after 20 ms | shots that hit, goals, chat: what must arrive |
| Arrives | mostly. A lost one is not sent again, and order is not kept | always, in order, while the connection stays |
| At most | 1,100 bytes | 16 KiB |

A fast message that is too large for the network between two people goes the reliable way.

### The line

The page does not connect by itself, its policy forbids that. Veyvox does, in a worker or a thread of its own, and the
messages come to the game past the page of Veyvox, which also draws the call.

```js
const line = await veyvox.connect();

line.on('message', ({ data, from, reliable }) => take(new DataView(data)));
line.on('open', hello);               // again after it was away
line.on('away', showThatWeWait);
line.on('close', ({ code }) => over(code));

line.send(input);                      // fast, to the rules on the server
line.send('ready', { reliable: true });
line.send(wave, { to: 'all' });        // to the other players
```

| | |
|---|---|
| `connect()` | answers when messages arrive and the time of the room is known. Refused with `not_permitted` (the manifest has no `realtime.data`, or this person may not play here), `closed` (the room or the call ended) or `replaced` (it was called again, which ends the line before). While the server is away it goes on trying |
| `send(data, {to, reliable}?)` | `data` is text, an `ArrayBuffer` or a view, which is copied. `to` is `'game'`, `'all'`, a user id or several. Says `false` while there is no connection. Throws if it is too large |
| `on('message', …)` | `from` is a user id or `'game'`. What comes before the first listener waits, up to 1,024 messages |
| `seat`, `peers`, `on('peers', …)` | one's own place, and the **others**: `{id, displayName, avatarUrl, seat, isConnected}` |
| `ticksPerSecond` | of the simulation, or `null` |
| `time` | the time of the room, see below |
| `roundTrip`, `jitter`, `loss` | milliseconds to the server and back, how much that varies, and the part of the questions of the last ten seconds without an answer |
| `isCongested`, `on('congested', …)` | this network cannot carry what is sent: send less |
| `on('error', …)` | `rate_limited` or `not_peer`: something was not sent. At most one of each code in a second |
| `close()`, `on('close', …)` | ends it. `code` says why it is over: `null` if the game did it, `closed` if the room or the call ended, `not_permitted` if this person may not be there any more |

**When the connection breaks** Veyvox comes back by itself on the same line, and the seat is kept. `away` and then `open`
say so. What was sent meanwhile did not arrive.

**Limit.** 400 messages and 512 KiB a second, counted when sending. A message to three named people counts three
times, one to `'all'` or `'game'` once. The server counts as well: it drops fast messages that are too many and lets
reliable ones wait. Somebody who cannot take their reliable messages fast enough is disconnected and comes back.

### The time of the room

`line.time` is the clock of the room in milliseconds, as the server has it now. It is steady, never goes back while
the connection stays, and is put right so slowly (5 %) that nobody sees it. After a break it is found anew before `open`, and
can jump: throw away what was waiting for a step then. With a simulation, step `n` happens at
`n * 1000 / ticksPerSecond`, and the first step is 1. So a page that is told "step 640" knows when that was, and every player
knows the same.

That is the half of an action game that is easy to get wrong. How the parts fit:

- **One's own player moves at once.** Run the same rules in the page with the input, send the input with the step it is
  for, and keep it until the server has said what came of it. If the server says something else, start from there and
  apply what it has not seen yet.
- **Send inputs early.** An input for step `n` has to be there before step `n`: aim for
  `line.time + line.roundTrip / 2 + 2 * line.jitter`, and one step more. Repeat the last few inputs in each message, so a
  lost one costs nothing.
- **Show the others a little late**, between two snapshots that are there: two or three snapshots behind
  `line.time - line.roundTrip / 2`.
- **Judge a shot by what the shooter saw.** They send the step they were looking at. The rules keep the last steps, go
  back to it, but no further than `latency` says is honest, and look whether it hit. Honest is the whole way there and
  back, because what the shooter saw was on its way for one half and the input is sent early by the other, then what the
  page shows late on purpose and sends early besides, and some more, since `latency` is smoothed: 30 to 50 ms do.

How the time is found: the page asks the room four times a second, and often in the first half second. Of the last eight
answers the fastest one counts, since it was held up least.

### The simulation

`simulation.module` is a WebAssembly module with the rules, which `veyvox-play` calculates `ticksPerSecond` times a
second, in a thread of its own for each room. Players send what they do, the module says where everything is. The
result does not depend on the computer of a player, and cheating is harder.

How many steps: 128 for a shooter that wants to be exact, 60 or 64 for most games, 20 to 30 where nothing is aimed. Every
step costs the server of somebody, and half the steps cost half.

**It exports**

| | |
|---|---|
| `memory` | |
| `allocate(length) -> address` | room for what the next call gets |
| `start(address, length)` | once, first: the JSON that `createRoom` returned as `simulation` |
| `enter(seat, address, length)` | a player is there. The bytes are the user id, as text |
| `leave(seat)` | they are not there any more. They come back with `enter` and the same seat |
| `message(seat, reliable, address, length)` | what a player sent to `"game"` |
| `tick()` | one step |
| `hear(address, length)` | optional: JSON from `host.tellSimulation` |
| `latency(seat, microseconds)` | optional: how long a message takes to this player and back, smoothed. Four times a second |

**It imports from `veyvox`**

| | |
|---|---|
| `send(seat, reliable, address, length)` | to one seat, or to everybody with 255 |
| `say(address, length)` | JSON for `handleSimulation`, at most 64 KiB |
| `log(address, length)` | a line for the log, at most 1,024 bytes |

All numbers are `i32`. In Rust, with `crate-type = ["cdylib"]` and the target `wasm32-unknown-unknown`, that is:

```rust
#[link(wasm_import_module = "veyvox")]
unsafe extern "C" {
    fn send(seat: u32, reliable: u32, address: *const u8, length: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn tick() {
    let world = step(); // one step of the rules, as bytes
    unsafe { send(255, 0, world.as_ptr(), world.len()) };
}
```

- **No clock, no chance, no files, no network.** Time is the number of `tick`s, and a seed for chance comes in the
  setup. So the module calculates the same everywhere, and the page can run it too, to show a player's own steps
  before the server confirms them. Put it below `web/` as well for that, or only there.
- Seats are 0 to 63. A player keeps the seat when the connection drops, and it is free again when they leave the room.
- Time stands still while no player is connected. Steps that are more than 100 ms late are left out.
- It starts with the first player, or with the first `tellSimulation`. What the server part says before is kept.
- The module is compiled once, and not again for the next room.
- A step that happens 128 times a second does not have to be sent as often. Sending every second or fourth step, and
  drawing between two of them, saves the upload of the server.

| Limit | |
|---|---|
| Memory | 128 MiB |
| `start` | 5 s |
| every other call | about 1 s. That is only a stop for a game that never comes back: at 128 steps one has 7.8 ms, and all games share the processor |
| Messages that wait | 4,096. After that fast ones are dropped, and whoever sends a reliable one is disconnected |

A module that breaks a limit, sends to a seat above 63 or says too much at once (256 messages that wait) is
ended. The connections of its room close, and `handleSimulation` gets `{"failed": "<reason>"}`. The next player
who comes in starts it again with the same setup. The server part decides what that means for the match.

**Both parts together.** The server part has the room, the people and the ranking. The simulation has the match.
The simulation says who won with `say`, and the server part settles the round. `tellSimulation` works from the
moment `createRoom` has answered, and throws before.

### How a connection comes about

1. The page asks. Veyvox asks the server: `POST /channels/:id/games/:gameId/rooms/:roomId/realtime`.
2. The server looks whether the person sits in that call and has that room open, and answers
   `{url, certificate, relay, ticket}`. The ticket is good for one connection and 30 seconds.
3. The client connects to `url`: a browser with WebTransport, in a worker, and the apps with QUIC. The certificate is
   made by `veyvox-play` itself. It is accepted because its SHA-256 is in the answer, so no domain and no certificate
   of the operator is needed. Browsers accept such certificates for two weeks at most; there is a new one every 4 days.
4. If nothing is connected after 2.5 seconds, or the browser has no WebTransport, it uses the WebSocket `/api/play` of
   the server. All messages arrive there too, but a lost packet holds up everything behind it.
5. If the connection breaks, it tries again at once, then after 250 ms, 1 s and every 2 s, and changes between
   the two ways.

A connection without a sign of life for 10 seconds is over. Leaving the room or the call, opening another room and
the end of the room close it. A person has one game connection at a time.

While a game is connected, the client lowers the bitrate of the own screen share if the share fills the upload
(`crates/call/src/quality/uplink.rs`). Otherwise the messages of the game wait behind it
([voice.md](voice.md#a-share-beside-a-game)).

### Ports and settings

| Variable | Default | |
|---|---|---|
| `GAME_PORT` | `7777` UDP | games. It has to be open; without it players use the WebSocket |
| `GAME_LISTEN` | all addresses | the address the program listens on |
| `GAME_PUBLIC_HOST` | host of the public address | where players connect, if that is another host, or `host:port` |
| `GAME_PROGRAM` | beside the server program | path of `veyvox-play` |
| `GAME_ENGINE` | beside the server program | path of the JavaScript engine for server parts |
| `GAMES_DATA_DIR` | `games` in the data folder | packages |
| `GAMES_PLUGIN_MEMORY_MB` | `128` | memory of a server part |
| `GAMES_AUTO_UPDATE_INTERVAL_MS` | 6 hours | how often the server looks for updates |
| `DEFAULT_JUNO_MANIFEST_URL`, `DEFAULT_JOLF_MANIFEST_URL` | the published ones | empty for none |
| `GAMES_FROM_THIS_MACHINE` | `false` | manifests from this computer too, for authors |

`7777` cannot go through a proxy for HTTP or a tunnel: see [deployment.md](deployment.md).

## Ranking

A server part with `ranking.write` tells the result of a round once:

```js
host.progression.settleRound({
  roundId: 'a-unique-id', spaceId, channelId,
  participants: [
    { userId: '1', place: 1, score: 21, xp: 100, outcome: 'completed' },
    { userId: '2', place: 2, score: 17, xp: 60, outcome: 'completed' },
    { userId: '3', place: null, score: 3, xp: 0, outcome: 'abandoned' },
  ],
});
```

| Field | |
|---|---|
| `roundId` | the same id again answers what was stored the first time and counts nothing. So a game can repeat a call |
| `finishedAt` | optional: milliseconds or an ISO text |
| `scoringVersion` | optional, `1`: for a game that counts differently one day |
| `place` | from 1, several people can share one. `1` counts as a win |
| `xp` | from 0. The game decides how much |
| `outcome` | `completed`, or `abandoned` and `unranked`, which have no place and no XP |
| `team` | optional |

It answers `{roundId, status: 'credited', participants}` as it was stored. Everybody named has to be a person in the space,
once; otherwise it throws a `GameProgressionError` that says what is wrong. Everything is stored together or not at all. The server
does not check whether a result is fair: it trusts the server part, and that never trusts the page.

The ranking of a game in a space sorts by XP. Whoever has the same XP has the same place. It lists members who
finished at least one round. `veyvox.ranking`, `readRanking` and
`GET /spaces/:id/games/:gameId/ranking` give the same: `{gameId, spaceId, limit, offset, total, entries, me}`, with up to
50 entries of `{user, rank, totalXp, wins, completedRounds}`. `user` is a profile as `getProfiles` has it, and `me` is
whoever asks. Rankings stay when a game is removed, and go with the space or the account.

## Security

A game is code of somebody else. An admin decides to install it, and these limits hold for all games.

**The page**

- `<iframe sandbox="allow-scripts allow-pointer-lock">`, without `allow-same-origin`. The page has no origin: no
  cookies, no storage, no way to the page of Veyvox or its session, although its files come from the same server.
  **Never add `allow-same-origin`**, a game could then act with the account of the player.
- Its Content Security Policy allows scripts and `fetch` from the files of the game only, and styles, pictures, sound and
  fonts from the server only. There is **no way to another server or another part of this one**, and no WebSocket.
  WebAssembly may run, `eval` may not.
- `connect-src` does not cover WebRTC, and browsers ignore the policy that would. The server therefore sends every
  script of a game with one line before it that takes `RTCPeerConnection` away (`NO_CONNECTIONS` in
  `http/game_pages.rs`). A frame that the game makes has another origin, so it cannot get it from there either.
  A game cannot use the `integrity` attribute for its scripts.
- The policy names the server by its address, as `'self'` means nothing in a page without an origin
  (`content_policy` in `http/game_pages.rs`).
- Veyvox takes bridge messages only from the frame of the game.
- In the app for computers all of this holds as well, and the engine refuses more by itself (`pages::fence`,
  `embed::guard`): a game loads nothing but its own files and what the server has for it, goes nowhere, and gets no
  permission, download, dialog, menu or tool for developers. A link that somebody clicks opens in their browser. The
  processes of pages run in the sandbox of Chromium, and never without it.

**The server part and the simulation** run in WebAssembly, without files, network or environment, with the limits
above. A mistake in the JavaScript engine is inside that sandbox as well.

**What a game never gets from Veyvox:** the session of a player, e-mail addresses, messages, IP addresses, and anything
of other games. It gets ids, names and pictures of people in the space. Players are never connected to each other, so
nobody learns the address of somebody else.

## Measuring

| What | How |
|---|---|
| The server part | `cargo run --release -p veyvox-plugins --example measure -- <engine.wasm> <server.mjs> [bots]` plays a game with bots and prints the time to compile and start, the memory, and the median, the 99th percentile and the worst time of each method. It is for games that know the commands `addBot` and `start`, like Juno and Jolf |
| The engine for it | `cargo build -p veyvox-game-js --profile game-engine --target wasm32-wasip1`, then `target/wasm32-wasip1/game-engine/veyvox-game-js.wasm` |
| The connection | `roundTrip`, `jitter`, `loss` and `isCongested` of the line |
| A running server | the metrics `veyvox_game_plugin_starts_total`, `veyvox_game_plugin_crashes_total`, `veyvox_game_plugins_running` and `veyvox_game_rooms` |

Measure your own frames in the game itself. In browsers made from Chromium, and in the app for computers, its page has a
process of its own, but the graphics card is shared with the call.

## Where it is

| Path | What |
|---|---|
| `crates/services/src/games/manifest.rs` | what a manifest may say, signatures |
| `crates/services/src/games/{install,archive,library}.rs` | installing, updating, going back; unpacking; what is installed and where it can be played |
| `crates/services/src/games/{runtime,rooms,host}.rs` | programs that run, crashes, versions; rooms; what a game can ask |
| `crates/services/src/games/progression.rs` | results and rankings |
| `crates/services/src/play.rs`, `crates/server/src/play.rs` | who may connect, rooms in `veyvox-play`; the relay |
| `crates/plugins/` | the sandbox: messages, limits, WASI |
| `crates/game-js/` | the JavaScript engine; `prelude.js` is what games find in it |
| `crates/play/` | `veyvox-play`: `door.rs` lets in, `room.rs` passes on, `simulation.rs` and `simulation/module.rs` calculate, `pace.rs` limits, `wire.rs` has the bytes, `relay.rs` is the way over the WebSocket, `simulation/compiled.rs` keeps compiled modules |
| `crates/protocol/src/play.rs` | messages between the server and `veyvox-play` |
| `crates/protocol/src/games.rs` | what clients hear of games and their rooms |
| `crates/ui/src/{games,pages}/` | choosing and playing, in every client: `arcade.rs` has the game that is open, `pages/view.rs` shows a page and hears the mouse and keys for it |
| `crates/pages/` | rules without a system: the bridge, the connection, what a page may reach, and what the app and the engine say to each other |
| `crates/pages/src/page/` | the scripts beside a game: `bridge.js` hands messages on, `sounds.js` plays |
| `crates/game-link/` | the connection of a game: QUIC and WebSocket in the apps, WebTransport and WebSocket in a browser |
| `crates/web/src/pages/` | games in a browser: the frame, and the worker that has the rules and the connection |
| `crates/web/page/games.js` | in a browser: keeps the frame over its place, as one that is moved starts over; the keyboard; the whole screen |
| `crates/embed/` | the engine for pages on a computer |
| `crates/desktop/src/pages/` | finds, starts and ends the engine, and holds the mouse |
| `crates/android/src/pages/` | the web views of Android, which lie behind what the app draws |
| `crates/server/src/http/{games,game_pages}.rs` | routes; files and their policy |
| `crates/server/src/http/game_pages/` | `veyvox.js`, what a game imports, and its types |
| `crates/server/src/config/operations.rs` | settings of server parts; those of `veyvox-play` are in `crates/play/src/config.rs` |

Tests are in `crates/server/tests/api/games/`, `crates/server/tests/api/play.rs`, `crates/play/tests/play/`,
`crates/plugins/tests/`, `crates/game-js/tests/`, `crates/embed/tests/`, `crates/page/tests/browser/games.test.mjs`,
`scripts/games-module.test.mjs` and `scripts/web-games.test.mjs`, and beside the code in `crates/pages`.
