#!/bin/sh
# Starts as root only to give the data directory to the user the server runs as, then
# becomes that user for good.
set -e

# Voice needs an address that clients reach directly. DOMAIN without its port is one
# wherever nothing stands between it and this machine.
if [ -z "${MEDIA_PUBLIC_HOST:-}" ] && [ -n "${DOMAIN:-}" ]; then
  MEDIA_PUBLIC_HOST="${DOMAIN%%:*}"
  export MEDIA_PUBLIC_HOST
fi

if [ "$(id -u)" != 0 ]; then
  exec "$@"
fi

# Only what is not theirs yet: going over a large uploads/ at every start takes long on
# a slow disk. Some network drives refuse, and the server may still be able to write.
mkdir -p /app/data/uploads || true
find /app/data ! -uid 1000 -exec chown 1000:1000 {} + 2>/dev/null || \
  echo "docker-entrypoint: could not give /app/data to uid 1000; make sure that it can write there" >&2

exec setpriv --reuid=1000 --regid=1000 --clear-groups "$@"
