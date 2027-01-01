# 0008: Error reports and direct connections are choices

- **Status**: Accepted. The choice about direct connections went with them in [0011](0011-one-games-api.md).
- **Date**: 2026-12-30

## Problem

Clients told the server what goes wrong, and nobody could turn that off or was told of it. An operator had
to read files on the server to see any of it. Whether a game may connect players directly, which shows them each
other's IP address, was decided by the admin alone.

## Decision

- **Two settings of the account, both on at first**: `error_reports` and `direct_connections`. They are on
  the page for privacy, and the privacy policy names both.
- **Of the account and not of the device**, so that somebody decides once for the page, the computer and the phone.
  A device remembers the choice about reports for each server, because an app can fail before anybody signs in.
- **The server enforces the one about direct connections.** Whoever refuses gets rooms without that
  feature, so older clients obey it too. The client enforces the one about reports: they are sent without an
  account, and the server could not tell whose they are without learning more than it should.
- **Reports keep to fixed words and numbers.** They got the system, and the places of errors in the client's own log,
  but not the text of such errors: it can have a name, an address or a message in it.
- **Admins see the failures in the settings of the instance**, counted, and copy one as text for an issue. Nothing is
  sent to the project or to GitHub by itself.

## What else was considered

- **Off until somebody turns it on.** Almost nobody would, and failures of a beta would stay unknown. What
  is sent is about the program and not about people.
- **Complete logs of the clients.** They would say more, also about people, on servers whose operators the project does
  not know.
- **Leaving a room when a player refuses direct connections.** The way over the server always works, so nobody has to be
  kept out of a game.
