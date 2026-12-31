# shellcheck shell=bash
# What install.sh, update.sh, backup.sh and restore.sh share. They source it from the
# directory of the instance.

SERVICE="veyvox"
CONTAINER="veyvox"
# The user the server runs as inside the container, and whom ./data belongs to.
RUN_AS="1000:1000"

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
CYAN='\033[0;36m'
BOLD='\033[1m'
NC='\033[0m'

info()    { echo -e "${BLUE}[INFO]${NC} $*"; }
success() { echo -e "${GREEN}  OK ${NC} $*"; }
warn()    { echo -e "${YELLOW}[WARN]${NC} $*"; }
error()   { echo -e "${RED}[ERR]${NC} $*" >&2; }
step()    { echo ""; echo -e "${BOLD}${CYAN}─── $* ───${NC}"; echo ""; }

# How to call Docker. connect_to_docker puts sudo in front where it is needed.
DOCKER=(docker)
COMPOSE=(docker compose)

connect_to_docker() {
  if ! docker info >/dev/null 2>&1; then
    if ! sudo docker info >/dev/null 2>&1; then
      error "Cannot connect to the Docker daemon."
      error "Is Docker running? Try: sudo systemctl start docker"
      return 1
    fi
    DOCKER=(sudo docker)
    COMPOSE=(sudo docker compose)
    info "Using sudo for Docker commands."
  fi

  if ! "${COMPOSE[@]}" version >/dev/null 2>&1; then
    error "'docker compose' is not available. This needs Compose v2:"
    error "https://docs.docker.com/compose/install/linux/"
    return 1
  fi
}

# One value of .env. The file is never sourced, so nothing in it can run.
env_val() {
  if [[ -f .env ]]; then
    grep "^${1}=" .env 2>/dev/null | head -1 | cut -d= -f2- || true
  fi
}

# Gives a value of .env another one, or takes it out if there is no second argument. The
# file stays the same one, with its owner and its mode.
set_env_val() {
  local name="$1" kept
  kept="$(grep -v "^${name}=" .env || true)"
  {
    if [[ -n "$kept" ]]; then printf '%s\n' "$kept"; fi
    if [[ $# -gt 1 ]]; then printf '%s=%s\n' "$name" "$2"; fi
  } > .env
}

# Runs a command as whoever this directory belongs to. What root gets from Git would not
# be theirs any more, and Git refuses root in a directory of somebody else.
as_owner() {
  local owner
  owner="$(stat -c %U . 2>/dev/null || true)"
  if [[ "$EUID" == 0 && -n "$owner" && "$owner" != root && "$owner" != UNKNOWN ]]; then
    runuser -u "$owner" -- "$@"
  else
    "$@"
  fi
}

# Whether a version is one for people who try what is not finished, as 1.19.0-beta-4.
is_early() {
  [[ "$1" =~ ^[0-9]+\.[0-9]+\.[0-9]+-[0-9A-Za-z.-]+$ ]]
}

# Whether a text has this line. `… | grep -q` would end the command before it early,
# which `set -o pipefail` takes for a failure.
contains_line() {
  local text="$1" line="$2"
  [[ $'\n'"$text"$'\n' == *$'\n'"$line"$'\n'* ]]
}

# A field of a container, or nothing if there is no such container.
container_field() {
  local container="$1" field="$2"
  "${DOCKER[@]}" container inspect --format "$field" "$container" 2>/dev/null || true
}

# running, restarting, exited, created and so on, or nothing.
container_state() {
  container_field "$1" '{{.State.Status}}'
}

is_healthy() {
  [[ "$(container_field "$1" '{{if .State.Health}}{{.State.Health.Status}}{{end}}')" == healthy ]]
}

# How often a server may end while it is waited for.
MAX_RESTARTS=3

restart_count() {
  local count
  count="$(container_field "$1" '{{.RestartCount}}')"
  printf '%s' "${count:-0}"
}

# Waits until a container is healthy, at most this many seconds. One that keeps ending
# is not waited for.
wait_until_healthy() {
  local container="$1" deadline=$(( SECONDS + $2 )) before
  before="$(restart_count "$container")"
  while (( SECONDS < deadline )); do
    if is_healthy "$container"; then
      return 0
    fi
    if (( $(restart_count "$container") - before >= MAX_RESTARTS )); then
      return 1
    fi
    sleep "${POLL_SECONDS:-3}"
  done
  return 1
}

# Says why a container does not work, for whoever has to find out.
explain_failure() {
  local container="$1" probe
  error "Its state: $(container_field "$container" '{{.State.Status}}, exit code {{.State.ExitCode}}, started again {{.RestartCount}} times')"
  probe="$(container_field "$container" '{{if .State.Health}}{{range .State.Health.Log}}{{.Output}}{{end}}{{end}}')"
  if [[ -n "${probe//[[:space:]]/}" ]]; then
    error "What its health check said:"
    printf '%s\n' "$probe" | tail -5 | sed 's/^/       /' >&2
  fi
  error "The end of its log:"
  "${DOCKER[@]}" logs --tail 40 "$container" 2>&1 | sed 's/^/       /' >&2 || true
}

# The image that Compose starts, by name.
image_reference() {
  local images
  images="$("${COMPOSE[@]}" config --images "$SERVICE" 2>/dev/null || true)"
  printf '%s' "${images%%$'\n'*}"
}

# Fetches the image, or builds it where this instance is built from its source.
fetch_image() {
  local channel="$1" commit
  if [[ "$channel" == source ]]; then
    commit="$(as_owner git rev-parse --short HEAD 2>/dev/null || true)"
    info "Building the image from this directory. The first time takes long and needs about 4 GB of memory."
    # AGPL-3.0 § 13: the instance says which source it was built from.
    "${COMPOSE[@]}" build --build-arg VEYVOX_COMMIT="$commit" "$SERVICE"
  else
    info "Pulling $(image_reference)"
    "${COMPOSE[@]}" pull "$SERVICE"
  fi
}

# Runs shell code as root on ./data, at /data. Its files belong to the user of the
# server, and whoever runs these scripts may not be able to change them.
in_data() {
  local code="$1"
  shift
  "${DOCKER[@]}" run --rm --network none --user 0:0 --entrypoint sh \
    -v "$PWD/data:/data" "$(image_reference)" -c "$code" sh "$@"
}

# A free name for a database that is put aside, in data/backups/.
# No server ever deletes one with this ending.
aside_name() {
  local prefix="$1" name
  name="$prefix-$(date -u +%Y%m%dT%H%M%S)-pre-restore.db"
  while [[ -e "data/backups/$name" ]]; do
    sleep 1
    name="$prefix-$(date -u +%Y%m%dT%H%M%S)-pre-restore.db"
  done
  printf '%s' "$name"
}

# Moves the database of the new server into data/backups/, if there is one, and says so.
# Its -wal has what is not in the .db file yet. That goes first: a new database must
# never find the -wal of another one beside it.
put_database_aside() {
  # shellcheck disable=SC2016 # it runs in the container
  in_data '
    set -e
    cd /data
    if [ ! -e veyvox.db ]; then exit 0; fi
    mkdir -p backups
    if [ -s veyvox.db-wal ]; then mv veyvox.db-wal "backups/$1-wal"; fi
    rm -f veyvox.db-wal veyvox.db-shm
    mv veyvox.db "backups/$1"
    sync
    echo "The database of before is now data/backups/$1"
  ' "$(aside_name veyvox)"
}
