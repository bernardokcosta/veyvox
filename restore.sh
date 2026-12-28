#!/usr/bin/env bash
# Puts a copy of the database from data/backups/ in place.
#
# Usage:
#   ./restore.sh              List the copies.
#   ./restore.sh <copy.db>    Put this one in place, after asking.
#
# A copy that Veyvox 1.x made works too: it is converted again at the next start.
# The database of now is kept in data/backups/ in every case.
set -euo pipefail
cd "$(dirname "$0")"
# shellcheck source=scripts/ops/common.sh
source scripts/ops/common.sh
# shellcheck source=scripts/ops/from-1.x.sh
source scripts/ops/from-1.x.sh

COPIES="data/backups"

list_copies() {
  local copies copy
  shopt -s nullglob
  copies=("$COPIES"/*.db)
  shopt -u nullglob
  if [[ ${#copies[@]} -eq 0 ]]; then
    echo "There are no copies in $COPIES."
    return
  fi

  echo "Copies, the newest first:"
  while IFS= read -r copy; do
    printf '  %s  (%s)\n' "$(basename "$copy")" "$(du -h "$copy" | cut -f1)"
  done < <(ls -1t "${copies[@]}")
  echo ""
  echo "To put one in place: ./restore.sh <name>"
}

# Prints whose database a copy is: current or legacy. Reads all of it. A copy with a
# -wal makes SQLite put an index beside it, which nobody needs afterwards.
examine_copy() {
  # shellcheck disable=SC2016 # it runs in the container
  "${DOCKER[@]}" run --rm --network none --user 0:0 --entrypoint sh \
    -v "$PWD/data:/app/data" "$(image_reference)" -c '
      copy="/app/data/backups/$1"
      result=0
      veyvox check "$copy" || result=$?
      rm -f "$copy-shm"
      if [ ! -s "$copy-wal" ]; then rm -f "$copy-wal"; fi
      exit "$result"
    ' sh "$1"
}

# Everything that can run out of space comes first, under another name. The database in
# use changes only at the end, by renaming. What is not in a .db file yet is in the -wal
# beside it, so the two stay together.
put_in_place() {
  local copy="$1" database="$2" saved="$3"
  # shellcheck disable=SC2016 # it runs in the container
  in_data '
    set -e
    cd /data
    copy="backups/$1"
    database="$2"
    saved="backups/$3"
    new="$database.restoring"
    trap "rm -f $new $new-wal $saved.partial $saved-wal.partial" EXIT

    cp "$copy" "$new"
    if [ -s "$copy-wal" ]; then cp "$copy-wal" "$new-wal"; fi
    if [ -f "$database" ]; then
      cp "$database" "$saved.partial"
      if [ -s "$database-wal" ]; then
        cp "$database-wal" "$saved-wal.partial"
        mv "$saved-wal.partial" "$saved-wal"
      fi
      mv "$saved.partial" "$saved"
    fi
    sync

    rm -f "$database-wal" "$database-shm"
    mv "$new" "$database"
    if [ -f "$new-wal" ]; then mv "$new-wal" "$database-wal"; fi
    sync
  ' "$copy" "$database" "$saved"
}

if [[ $# -eq 0 ]]; then
  list_copies
  exit 0
fi

NAME="$(basename "$1")"
if [[ ! -f "$COPIES/$NAME" ]]; then
  error "There is no $NAME in $COPIES."
  exit 1
fi

connect_to_docker
if is_from_1x; then
  error "This instance still runs Veyvox 1.x. Finish ./update.sh first."
  exit 1
fi

info "Checking $NAME..."
if ! KIND="$(examine_copy "$NAME")"; then
  printf '%s\n' "$KIND" >&2
  error "This copy cannot be used. Nothing was changed."
  exit 1
fi

case "$KIND" in
  current) DATABASE="veyvox.db" SAVED="$(aside_name veyvox)" ;;
  legacy)  DATABASE="backspace.db" SAVED="$(aside_name backspace)" ;;
  *)
    error "It is not clear what kind of copy this is: $KIND. Nothing was changed."
    exit 1
    ;;
esac

echo "This puts $NAME in the place of the database. What was written since is no longer"
echo "in it. The database of now is kept in $COPIES."
if [[ "$KIND" == legacy ]]; then
  echo "The copy is from Veyvox 1.x, so the server converts it when it starts."
fi
read -rp "Go on? [y/N] " answer || answer=""
if [[ "${answer,,}" != y ]]; then
  echo "Nothing was changed."
  exit 0
fi

info "Stopping the server..."
"${COMPOSE[@]}" stop "$SERVICE"

if ! put_in_place "$NAME" "$DATABASE" "$SAVED"; then
  error "That failed, often because the disk is full. The server is stopped."
  if [[ -f "$COPIES/$SAVED" ]]; then
    error "To go back to the database of before: ./restore.sh $SAVED"
  else
    error "The database was not changed: 'docker compose up -d $SERVICE' brings it back."
  fi
  error "Or free some space and run this again."
  exit 1
fi

# Without a new database the server converts the old one.
if [[ "$KIND" == legacy ]] && ! put_database_aside; then
  error "data/veyvox.db could not be moved to $COPIES. The server would go on with it, and"
  error "is stopped. Run this again."
  exit 1
fi

info "Starting the server..."
"${COMPOSE[@]}" up -d --no-deps "$SERVICE"
success "Done. To see how it goes: docker compose logs -f $SERVICE"
if [[ "$KIND" == current && -f "$COPIES/$SAVED" ]]; then
  echo "To undo it: ./restore.sh $SAVED"
fi
