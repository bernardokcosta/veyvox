#!/usr/bin/env bash
# Restore the Veyvox SQLite DB from a snapshot in data/backups/.
# Usage:
#   ./restore.sh                 List available snapshots.
#   ./restore.sh <snapshot.db>   Restore the named snapshot (path or basename).
set -euo pipefail
cd "$(dirname "$0")"

BACKUP_DIR="data/backups"
DB="data/backspace.db"

if [[ ! -d "$BACKUP_DIR" ]]; then
  echo "No backups directory at $BACKUP_DIR." >&2
  exit 1
fi

# No arg: list snapshots newest-first and exit.
if [[ $# -eq 0 ]]; then
  shopt -s nullglob
  snaps=("$BACKUP_DIR"/*.db)
  shopt -u nullglob
  if [[ ${#snaps[@]} -eq 0 ]]; then
    echo "No snapshots found in $BACKUP_DIR."
    exit 0
  fi
  echo "Available snapshots (newest first):"
  for f in $(ls -1t "$BACKUP_DIR"/*.db); do
    printf "  %s  (%s)\n" "$(basename "$f")" "$(du -h "$f" | cut -f1)"
  done
  echo ""
  echo "Restore with: ./restore.sh <snapshot-filename>"
  exit 0
fi

# Resolve the snapshot to a basename inside BACKUP_DIR (restore is always from data/backups/).
SNAP_NAME="$(basename "$1")"
if [[ ! -f "$BACKUP_DIR/$SNAP_NAME" ]]; then
  echo "Snapshot not found in $BACKUP_DIR: $SNAP_NAME" >&2
  exit 1
fi

# Check the snapshot BEFORE anything stops. The app image is the one place on the
# host that certainly has SQLite; the code is passed inline so it does not depend
# on the version of that image. Exit 3 means "opened it, and it is damaged".
# A pre-restore copy can carry its own -wal: SQLite then needs a -shm index beside
# it, which is derived data and is removed again.
CHECK_JS='
const fs = require("node:fs");
const file = "/app/data/backups/" + process.argv[1];
const Database = require("better-sqlite3");
let result;
try {
  const db = new Database(file, { readonly: true, fileMustExist: true });
  try { result = db.pragma("quick_check(1)", { simple: true }); } finally { db.close(); }
} catch (err) { result = err.message; }
fs.rmSync(file + "-shm", { force: true });
if (result !== "ok") { console.error("Integrity check: " + result); process.exit(3); }
'
echo "Checking $BACKUP_DIR/$SNAP_NAME..."
CHECK_STATUS=0
docker compose run --rm --no-deps -T --entrypoint node -w /app/packages/server backspace \
  -e "$CHECK_JS" "$SNAP_NAME" </dev/null || CHECK_STATUS=$?
if [[ $CHECK_STATUS -eq 3 ]]; then
  echo "This snapshot is damaged. Nothing was changed; choose another one." >&2
  exit 1
elif [[ $CHECK_STATUS -ne 0 ]]; then
  echo "WARNING: the snapshot could not be checked (see the error above)." >&2
fi

echo "About to restore: $BACKUP_DIR/$SNAP_NAME"
echo "This will REPLACE $DB. The current DB is saved first as a pre-restore snapshot."
read -rp "Continue? [y/N] " yn
[[ "${yn,,}" == "y" ]] || { echo "Aborted."; exit 0; }

echo "[1/3] Stopping backspace container..."
docker compose stop backspace

# data/backspace.db and data/backups/ are container-owned (uid 1000, the non-root runtime
# user). The host user cannot cp/rm them directly, so do the swap inside a throwaway root
# container that mounts data/ (root can rewrite the uid-1000-owned files).
# (youruser is in the docker group on both boxes — no sudo prompt.)
#
# Everything that can run out of space happens first, under temporary names. The live
# database is touched only by the last lines, which are renames within one directory.
#
# The -wal holds commits that are not in the .db file yet whenever the server did not
# stop cleanly, so it is kept with the pre-restore copy under the matching name:
# SQLite, and this script, read the pair as one database.
PRE_RESTORE="backspace-$(date -u +%Y%m%dT%H%M%S)-pre-restore.db"
while [[ -e "$BACKUP_DIR/$PRE_RESTORE" ]]; do
  sleep 1
  PRE_RESTORE="backspace-$(date -u +%Y%m%dT%H%M%S)-pre-restore.db"
done
echo "[2/3] Swapping DB inside a root container (pre-restore copy + install)..."
if ! docker run --rm -v "$(pwd)/data:/data" alpine sh -c '
  set -e
  cd /data
  new=backspace.db.restoring
  saved="backups/$1"
  trap "rm -f $new $new-wal $saved.partial $saved-wal.partial" EXIT
  cp "backups/$2" "$new"
  if [ -f "backups/$2-wal" ]; then cp "backups/$2-wal" "$new-wal"; fi
  if [ -f backspace.db ]; then
    cp backspace.db "$saved.partial"
    if [ -s backspace.db-wal ]; then
      cp backspace.db-wal "$saved-wal.partial"
      mv "$saved-wal.partial" "$saved-wal"
    fi
    mv "$saved.partial" "$saved"
  fi
  sync
  rm -f backspace.db-wal backspace.db-shm
  mv "$new" backspace.db
  if [ -f "$new-wal" ]; then mv "$new-wal" backspace.db-wal; fi
  sync
' sh "$PRE_RESTORE" "$SNAP_NAME"; then
  echo "The swap FAILED and the backspace container is stopped." >&2
  echo "Fix the cause (often a full disk) and run this command again." >&2
  if [[ -f "$BACKUP_DIR/$PRE_RESTORE" ]]; then
    echo "The previous database is saved as $BACKUP_DIR/$PRE_RESTORE." >&2
  else
    echo "$DB was not changed: 'docker compose start backspace' brings it back as it was." >&2
  fi
  exit 1
fi

echo "[3/3] Starting backspace container..."
docker compose start backspace
echo "Done. Watch health: docker compose logs -f backspace"
if [[ -f "$BACKUP_DIR/$PRE_RESTORE" ]]; then
  echo "Undo with: ./restore.sh $PRE_RESTORE"
fi
