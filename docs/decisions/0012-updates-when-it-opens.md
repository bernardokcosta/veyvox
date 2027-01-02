# 0012: New versions of the app when it opens

- **Status**: Accepted
- **Date**: 2027-01-01

## Problem

The app looked for a new version ten seconds after its start and every four hours, loaded it, and showed a card. It was
installed when somebody clicked, or when they quit. Most people do neither for days: closing the window only hides it.
So they used old versions against new servers. Whoever had a beta did not even hear of the next one, because GitHub's
`latest` never is a beta.

## Decision

**The start installs it.** Whoever opens the app sees its sign for a moment while it looks. If there is a new version,
the same screen shows how much of it is loaded, installs it, and the app opens again. Nobody is in a call yet and nobody
has written anything, so this is the only moment in which a new start costs nothing.

**The start never depends on it.** Without an answer the app opens after 4 seconds, and a button opens it while a version
loads. A version that was installed by a start and is offered again did not work; the next start goes on without it. A link that such a start was to open is noted beside it, and the new version opens it.

**There is nothing to choose.** Who has a beta gets every version, also the next one for everybody. Who has one for
everybody gets those. Installing the one or the other is the choice.

## What stays

The list of a release is signed, and only what it names is installed
([clients.md](../systems/clients.md#new-versions-of-the-app)). Betas are found with the public feed of the releases, which
nobody signed. Somebody who could change it can send the app to an older release, which is not installed, or hide a newer
one. They could do both before.

## Alternatives

- **A window of its own before the app**, as others have. It would have to end before the app begins to connect, so every
  start would be slower, for the few that find something.
- **Installing while the app is hidden.** Somebody may be in a call or wait for one, and a window that comes back by
  itself is a fright.
- **The API of GitHub** instead of the feed. It answers an address 60 times an hour, which a house or a company shares.
- **A certificate for Windows.** It is about another question: it removes the warning about an unknown publisher at the
  first installation. The app checks new versions with our own key. It can be added at any time.
