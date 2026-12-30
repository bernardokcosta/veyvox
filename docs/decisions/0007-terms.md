# 0007: Terms that everybody accepts

- **Status**: Accepted
- **Date**: 2026-12-30

## Problem

Nobody was told what Veyvox must not be used for, that it is for adults, or who is responsible for
what happens on a server. Operators had no place for terms of their own either.

## Decision

- **Two sets of terms.** Those of Veyvox are texts of the clients, in every language
  (`legal.json`), with a version, `VEYVOX_TERMS`. Those of the server are two texts that an admin
  writes, with a revision that grows by itself with every change.
- **People accept them in the client before they sign in or up**, with a box for being an adult and one
  for each set. Being an adult is a statement and nothing checks it.
- **The server keeps for each account which version, which revision and when.** Signing up without is
  refused. Signing in is not: a bot, a script or an older client would stop working. The client asks
  whoever has something left to accept, after signing in and before it shows anything.
- **It is decided once, when somebody comes in.** Terms that change while the app is open wait for the
  next start, so that they interrupt no call.
- **A client also remembers it for each server**, for the way to the form and for servers from before
  there were terms.

## The licence

Veyvox is AGPL-3.0-only, and derived from the work of others under it. Section 10 allows no further
restrictions of the rights it gives. So the terms are about conduct in the apps and page that the project
publishes, say themselves that the licence comes first, and are no condition for running, changing or
sharing the code.

## What else was considered

- **Refusing every request until the terms are accepted.** It would break bots and clients of before for a
  promise that the server cannot check anyway.
- **Asking for a date of birth or a document.** The project decided against any check of the age, and
  such data on every small server would be a danger of its own. An operator who has to check it has to do
  so by other means.
- **A table of all past acceptances.** The last one answers the question that matters, and keeps less
  about people.
