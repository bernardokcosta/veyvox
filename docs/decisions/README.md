# Architecture decision records

This directory holds the reasoning behind the decisions that shape the
codebase: the ones that set a convention every later change has to follow, or
that close off a path. The code shows what was decided. These files record
why, what else was on the table, and what it costs, so that the next person
does not have to reconstruct the argument from a pull request thread.

An ADR is written before implementation, as the outcome of a design note
issue (see "Architectural changes need a design note first" in
[AGENTS.md](../../AGENTS.md)). Not every proposal needs
one; a maintainer asks for an ADR when the decision is large enough that its
reasoning should outlive the pull request.

## When an ADR is required

A maintainer asks for one when a design proposal does any of:

- commits the project to a platform, runtime, or protocol choice that would
  take more than a release to reverse;
- introduces a convention that applies across the whole web client, server,
  or desktop shell rather than to one subsystem;
- resolves a disagreement between contributors, so the losing arguments are
  recorded alongside the winning one.

Subsystem specs in `docs/systems/` describe how something works today and are
updated in place. An ADR describes a choice at a point in time and is never
edited after acceptance except to change its status.

## Format

One Markdown file per decision, numbered in order of acceptance:
`NNNN-short-title.md`. Copy the skeleton below.

```markdown
# ADR NNNN: Title

| | |
|---|---|
| Status | Proposed / Accepted / Superseded by NNNN / Rejected |
| Date | YYYY-MM-DD |
| Issue | link to the design proposal |

## Summary

The decision in one paragraph, written so that a reader who stops here knows
what was chosen and the single strongest reason.

## Context

What exists today, what is missing, and the constraints that bound the
choice: platform facts, licensing, review capacity. Facts here
should be checkable; cite primary sources for platform behaviour.

## Decision

What is adopted, in enough detail that an implementation can be judged
against it. Name the primitives and where they live.

## Alternatives considered

Each option that was seriously on the table, and what it would have broken
or cost. Where another contributor argued for an option on the proposal,
record their argument here and credit them; the losing case is part of the
record, and the person who made it should see it kept.

## Consequences

What becomes easier, what becomes harder, and the rule other contributors
must now follow. Include what is deliberately not tested or not supported.
```

## Lifecycle

- **Proposed**: the pull request adding the file is open. Discussion happens
  on that pull request and on the linked issue.
- **Accepted**: merged. Implementation may begin, and pull requests for it
  link the ADR.
- **Superseded**: a later ADR replaces it. The old file stays, with its status
  updated and a link to the new one.
- **Rejected**: written up and merged because the reasoning is worth keeping
  even though the change is not.

## Index

| Number | Title | Status |
|---|---|---|
| 0002 | [DM conversation identity](0002-dm-conversation-identity.md) | Accepted |
| 0003 | [Native session revocation precision](0003-native-session-revocation-precision.md) | Accepted |
| 0004 | [The server in Rust](0004-rust-server.md) | Accepted |
| 0005 | [A process for each media worker](0005-media-worker-processes.md) | Accepted |
| 0006 | [Clients in Rust, starting with the computer](0006-native-clients.md) | Accepted |
| 0007 | [Terms that everybody accepts](0007-terms.md) | Accepted |
| 0008 | [Error reports and direct connections are choices](0008-privacy-choices.md) | Accepted |
| 0009 | [Updates from the panel, by a program beside the container](0009-updates-from-the-panel.md) | Accepted |
| 0010 | [H.265 for shared screens](0010-h265-for-shares.md) | Accepted |
| 0011 | [One API for games, made for real time](0011-one-games-api.md) | Accepted |
| 0012 | [New versions of the app when it opens](0012-updates-when-it-opens.md) | Accepted |
