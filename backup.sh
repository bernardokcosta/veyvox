#!/usr/bin/env bash
# Copies the database into data/backups/ while the server goes on. Uploads are not in it.
set -euo pipefail
cd "$(dirname "$0")"
# shellcheck source=scripts/ops/common.sh
source scripts/ops/common.sh
# shellcheck source=scripts/ops/from-1.x.sh
source scripts/ops/from-1.x.sh

connect_to_docker

if is_old_server_running; then
  "${DOCKER[@]}" exec -w /app/packages/server "$OLD_CONTAINER" \
    node --import tsx/esm src/scripts/snapshot.ts
  take_over_from_old_update
elif [[ "$(container_state "$CONTAINER")" == running ]]; then
  "${DOCKER[@]}" exec --user "$RUN_AS" "$CONTAINER" veyvox backup
else
  error "The $CONTAINER container is not running, so it cannot make a copy."
  exit 1
fi
