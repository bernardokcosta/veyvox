# 0009: Updates from the panel, by a program beside the container

- **Status**: Accepted
- **Date**: 2026-12-31

## Problem

An admin saw that there is a new version, and then had to sign in to the machine to install it. Many
instances stay on old versions because of that. Veyvox should update itself, and an admin should be able to
start an update where they read about it.

The server runs in a container. To replace a container one has to control Docker, and who controls Docker is
root on the machine. The server parses pictures, films, pages and games of strangers, so it should not have
that.

## Decision

- **The server only asks.** It leaves an empty file in its data directory. systemd on the host waits for it and
  runs `./update.sh`, the same script that operators run by hand, with its copy of the database and its way back.
- **The updater takes nothing from the server**, not even the version. Who took over the server could start
  an update to the newest version, and no more.
- **It says how far it is in a directory that the container can only read.** So the answer is there after the
  restart in the middle.
- **On by default**, and off with one switch. It looks every 6 hours, and waits for calls to end, because a
  restart ends them. A version that did not work on this machine is not tried again by itself.
- **Who runs a pre-release gets the next one**, and then the release. Everybody else never gets a pre-release.

## What else was considered

- **The Docker socket in the container.** Less to install, and any hole in the server would be one in the machine.
- **A second container with the socket**, as Watchtower. It needs the same rights all the time, knows nothing
  of the copy of the database or of the files beside the image, and is one more program to update.
- **A timer on the host that runs `./update.sh`.** Simple, but no button, no waiting for calls, and nobody sees in
  the panel what went wrong.

## What follows

- It works where systemd is. Elsewhere the panel shows the commands, as before.
- An instance from before this needs one more update by hand, which installs the updater.
- The new version of the server has to be healthy to stay. A mistake that a health check does not see reaches
  instances sooner than before, so pre-releases matter more.
