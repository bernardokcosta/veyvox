# Localization

The app speaks 25 languages. The server speaks none: it sends codes and data, and the client has the words.

| Where | What |
|---|---|
| `crates/locale/texts/<language>/<part>.json` | the texts |
| `crates/locale/formats.json` | how each language writes dates, numbers and lists |
| `crates/locale/src/` | finds a text, fills it, chooses the form for a number. Knows no screens |
| `crates/ui/src/texts.rs` | `Texts`, what every screen asks |
| `crates/protocol/src/error_codes.rs` | the codes of refusals |
| `scripts/check-i18n.mjs` | says what is wrong with the texts |
| `scripts/locale-formats.mjs` | makes `formats.json` |

`pnpm check:i18n` looks at all of it. It needs no build, and CI runs it.

## Languages

English (`en`, what all others are translated from), Russian, German, Portuguese, Chinese, Spanish, French, Italian,
Ukrainian, Polish, Dutch, Swedish, Danish, Norwegian (`nb`), Finnish, Czech, Romanian, Turkish, Arabic, Hindi, Indonesian,
Vietnamese, Thai, Japanese and Korean. `crates/locale/src/language.rs` has the list in the order of the settings.

- **A region does not matter.** `pt-PT` gets `pt`, which is Brazilian, and `zh-TW` gets `zh`, which is Simplified. That can
  be read; English often cannot. The settings write the variant beside the name: `Português (Brasil)`, `简体中文`. `no` is
  `nb`.
- A language is shown by its own name, so that somebody finds theirs in an app they cannot read.
- Arabic is written from right to left, and so is the whole app then (`Language::is_rtl`). What people wrote, such as a
  name or a message, has a direction of its own: give the element `dir: "auto"`.

**Which one somebody gets.** What they chose in Settings > Appearance, or else the first language of the system that the app
has, or else English. The choice belongs to the device, not to the account, and counts before anybody signs in. "Automatic"
is kept as such, not as the language it leads to today.

**What is missing is shown in English.** A new text needs only English; the translations may come later. A key that does not
even exist in English is shown itself.

**Loading.** Programs have all texts inside, packed for each language when they are built. The page of the browser loads its
language and English before it draws anything, so no English flashes up (`crates/page` writes one file for each). It also
has a manifest for each language, for those who install it.

## Texts

### Keys

`<part>:<element>.<meaning>`, as in `chat:composer.placeholder` or `voice:controls.mute`.

- A key says what a text means in the product, not what it says in English, and not in which file of the code it is used.
  `passwordLocalVerificationNote` is good, `yourPasswordIsVerifiedLocally` is not.
- One key for each meaning. Two buttons that say "Save" and save different things have two keys: another language may need
  two words.
- Write keys out in the code, `"voice:controls.mute"`. The check finds only those. Where one of several is meant, use a
  `match` with all of them.

| Part | Has |
|---|---|
| `common` | what is used everywhere: actions, states, units, names of colours |
| `auth` | signing in and up |
| `chat`, `dm`, `search`, `bookmarks` | messages, direct conversations, finding them |
| `voice` | calls, sharing, soundboard, games of a call |
| `spaces` | spaces, channels, members, roles, notifications |
| `social` | friends and profiles |
| `settings`, `admin` | settings of a person, of an instance |
| `uploads` | transfers, cutting pictures |
| `errors` | one text for each `ErrorCode` |
| `native` | choosing a server, menus, icon in the tray, shortcuts, when the app fails, Android |
| `desktop`, `mobile` | asking for microphone and camera, new versions; what only small screens have |

### Placeholders, numbers and markup

`{{name}}` is filled in. A translation has the same placeholders as English; it may put them elsewhere.

**Whatever counts has a form for each kind of number**, never an `s` that is added in the code:

```json
"deletedFiles_one": "Deleted {{count}} file",
"deletedFiles_other": "Deleted {{count}} files"
```

Every language has the forms that Unicode gives it:

| Forms | Languages |
|---|---|
| `_other` | zh, ja, ko, th, vi, id |
| `_one`, `_other` | en, de, nl, sv, da, nb, fi, tr, hi |
| `_one`, `_many`, `_other` | es, fr, it, pt; `_many` is for whole millions |
| `_one`, `_few`, `_other` | ro |
| `_one`, `_few`, `_many`, `_other` | ru, uk, pl, cs |
| `_zero`, `_one`, `_two`, `_few`, `_many`, `_other` | ar |

`_one` is not always 1: in Russian it is also 21, in French also 0. So `{{count}}` stays in the text; only where English
leaves it out may `_one` do the same, and Arabic `_one` and `_two`. Any language may have `_zero` for a sentence of its own
when there is nothing.

`<name>…</name>` marks a part that becomes a button, a link or bold, and `<br>` a new line. A translation has the same marks.

### For translators

- **One name for each thing.** What English always calls the same is called the same in a language, and that word is used for
  nothing else.
- Write as somebody would say it, not word for word. Short texts are on buttons: keep them short.
- Names stay: Veyvox, Backspace (the app and the key), WebRTC, `@everyone`.
- What may be the same as in English, such as "Status", stands in `scripts/i18n-allowlist.json`: a word for all languages,
  or one place with its reason. Everything else that is the same counts as forgotten.
- The folder has the shape that Weblate and other tools read, with `en` as the source.

## In the code

`use_texts()` gives `Texts`. What is drawn with it is drawn again when the language changes.

| Function | Gives |
|---|---|
| `get`, `fill` | a text, with or without values |
| `count`, `count_with` | the form for a number |
| `pieces` | a text in parts, for its marks |
| `number`, `tenths`, `hundredths`, `percent`, `milliseconds`, `speed`, `bytes`, `duration` | numbers and units |
| `list` | "Alice, Bob and Carol" |
| `date` with a `DateStyle` | a date or a time |
| `ago` | how much time passed: "20 hours ago" |
| `when` | when a message was sent: "Today at 14:05", "Yesterday at 23:00", and the date before that. The day is that of the calendar |
| `failure`, `refused` | why something did not work |

- Nothing formats a date or a number by itself, and no sentence is put together from pieces: other languages have another
  order.
- `formats.json` is taken from `Intl` of Node by `node scripts/locale-formats.mjs`, together with the examples that the tests
  of `crates/locale` compare with. Commit both. So every client writes the same, whatever its system has.
- **What people wrote** has its own direction. Give it `dir: "auto"`, so that an English name in an Arabic app keeps its
  order.

## Refusals of the server

A refusal has a `code`, `details` to fill in, and English words for logs and programs ([api.md](api.md#refusals)). Over the
WebSocket it is an `error` with the same ([websocket.md](websocket.md#the-session)).

- `errors.json` has a text for each `ErrorCode`, and `details` are its placeholders. A test in `crates/ui/src/texts.rs` fails
  if one is missing.
- A code never changes its meaning. A code that is gone is not used for something else.
- A code that this client does not know, from a newer server, is shown as the general failure. So a server cannot make a
  client show any text it likes.
- The code decides what the client does, never the English words.

**Lines of the system** in a conversation, such as "Alice added Bob", are stored as data with ids and names, and written by each
client in its language. A sentence that is stored on the server is a mistake.

A game brings its own texts and is told the language ([games-platform.md](games-platform.md)).

## The check

`node scripts/check-i18n.mjs` finds:

1. a file or key that English does not have, a name that is there twice, an empty text;
2. a number without one of the forms of its language, or forms where English has none;
3. other placeholders or marks than in English;
4. a text that is the same as in English and is not in the allowlist;
5. a key in the code of `crates/` that does not exist;
6. an English text that no code asks for, by its name or by what its name begins with. Those of `errors` are apart:
   the server says which of them it means.

It names all it finds at once. What a language lacks is no finding.

## Fonts

DM Sans covers Latin and Vietnamese. It has no Cyrillic, and one font for the words and another for the digits looks broken,
so Russian and Ukrainian use Inter for everything. Both are inside the app. Chinese, Arabic, Hindi, Thai, Japanese and Korean
use the fonts of the system: their fonts are several megabytes, and each system has a good one. The rules are the `:lang()`
ones in `crates/ui/styles/base.css`.

## Adding a language

1. A folder in `crates/locale/texts/` with every file of `en`.
2. A line in `languages!` in `crates/locale/src/language.rs`, and `is_rtl` if it needs it.
3. Its rule in `crates/locale/src/plural.rs`.
4. `node scripts/locale-formats.mjs`.
5. A font for its script in `base.css`, if DM Sans has none.
6. `pnpm check:i18n` and `cargo test -p veyvox-locale`, and a look at the app: whether a text fits only the eye can tell.
