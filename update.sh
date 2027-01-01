#!/usr/bin/env bash
# ============================================================
# Veyvox — update a running instance
# ============================================================
# Copies the database, gets the newest files and the newest image, restarts the server,
# waits until it is healthy and makes sure that it runs the new image. If any of that
# fails, the version from before comes back.
#
# Usage:
#   ./update.sh              Update, after asking once.
#   ./update.sh --check      Say whether there is an update. Changes nothing.
#   ./update.sh --yes        Update without asking (ssh, cron).
#   ./update.sh --no-backup  Do not copy the database first. Not recommended.
#
# An instance of a version that is not finished, as 1.19.0-beta-4, goes to the next one of
# them, or to the release. Everybody else only gets releases.
#
# The administration of Veyvox starts this too, see scripts/ops/updater.sh.
#
# An instance of Veyvox 1.x is moved to this version, see scripts/ops/from-1.x.sh.
#
# Only the server is ever restarted, and --remove-orphans is never used: other programs
# in the same Compose project are none of this script's business.
# ============================================================

set -euo pipefail
cd "$(dirname "$0")"
# shellcheck source=scripts/ops/common.sh
source scripts/ops/common.sh
# shellcheck source=scripts/ops/from-1.x.sh
source scripts/ops/from-1.x.sh

HEALTH_TIMEOUT=180
RELEASES="https://api.github.com/repos/bernardokcosta/veyvox/releases"

MODE="update"
ASSUME_YES=false
DO_BACKUP=true
# Set when this script starts itself again, after it got the newest files.
AFTER_PULL=false
# Tells ./backup.sh who calls it, see take_over_from_old_update.
export VEYVOX_UPDATE=1

for argument in "$@"; do
  case "$argument" in
    --check)      MODE="check" ;;
    --yes|-y)     ASSUME_YES=true ;;
    --no-backup)  DO_BACKUP=false ;;
    --after-pull) AFTER_PULL=true ;;
    --help|-h)
      sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      error "Unknown option: $argument"
      error "Run ./update.sh --help for usage."
      exit 1
      ;;
  esac
done

# Tells whoever started this, if it was the updater, why there is no newer version now.
report() {
  if [[ -n "${VEYVOX_UPDATE_REPORT:-}" ]]; then
    printf '%s' "$1" > "$VEYVOX_UPDATE_REPORT"
  fi
}

# ── What is there ───────────────────────────────────────────

require_installation() {
  local file
  for file in .env docker-compose.yml; do
    if [[ ! -f "$file" ]]; then
      error "There is no $file in $PWD."
      error "Run this in the directory of your instance, or ./install.sh first."
      return 1
    fi
  done

  if ! is_from_1x && [[ "$(container_state "$CONTAINER")" != running ]]; then
    error "The $CONTAINER container is not running."
    error "Start it first: docker compose up -d"
    return 1
  fi
}

# COMPOSE_FILE is in .env, where Compose reads it, so this is right in every mode.
require_service() {
  local services problem
  services="$("${COMPOSE[@]}" config --services 2>/dev/null || true)"
  if contains_line "$services" "$SERVICE"; then
    return 0
  fi

  error "Compose finds no '$SERVICE' service here."
  problem="$("${COMPOSE[@]}" config --quiet 2>&1 || true)"
  if [[ -n "$problem" ]]; then
    printf '%s\n' "$problem" | sed 's/^/       /' >&2
  fi
  error "If you have Compose files of your own, call the server '$SERVICE' there too. It was"
  error "'backspace' before. Also check COMPOSE_FILE in .env. Nothing was changed."
  return 1
}

# Asks the program itself, not the name of its image.
running_version() {
  if is_old_server_running; then
    "${DOCKER[@]}" exec "$OLD_CONTAINER" node -p \
      'require("/app/package.json").version' 2>/dev/null || true
  else
    "${DOCKER[@]}" exec "$CONTAINER" veyvox version 2>/dev/null || true
  fi
}

# prebuilt or source. install.sh writes it down once it knows.
install_channel() {
  local channel
  channel="$(env_val VEYVOX_INSTALL_CHANNEL)"
  printf '%s' "${channel:-$(env_val BACKSPACE_INSTALL_CHANNEL)}"
}

fetch_url() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --max-time 10 -H 'User-Agent: Veyvox' "$1" 2>/dev/null || true
  elif command -v wget >/dev/null 2>&1; then
    wget -qO- --timeout=10 --header='User-Agent: Veyvox' "$1" 2>/dev/null || true
  fi
}

# The versions that are described at an address, one on each line.
versions_at() {
  fetch_url "$1" | grep -o '"tag_name"[[:space:]]*:[[:space:]]*"v\{0,1\}[0-9][^"]*"' |
    sed 's/.*"v\{0,1\}\([^"]*\)"$/\1/' | grep -E '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$' || true
}

# The newest of the versions it is given. A tilde comes before everything else for sort,
# as a beta comes before its release.
newest_version() {
  sed 's/-/~/' | sort -V | tail -1 | sed 's/~/-/'
}

# What an instance with this version would be updated to.
version_after() {
  if is_early "$1"; then
    versions_at "$RELEASES?per_page=20" | newest_version
  else
    versions_at "$RELEASES/latest" | newest_version
  fi
}

check_for_release() {
  local latest
  step "Looking for a newer release"
  latest="$(version_after "$CURRENT_VERSION")"

  if [[ -z "$latest" ]]; then
    warn "GitHub did not answer, so nobody knows whether there is an update."
  elif [[ -z "$CURRENT_VERSION" ]]; then
    info "The newest release is $latest. Which one runs here could not be found out."
  elif [[ "$latest" == "$CURRENT_VERSION" ]]; then
    success "This is the newest release."
  else
    echo -e "  ${BOLD}Veyvox $latest is available.${NC} This is $CURRENT_VERSION."
    echo "  What is new: https://github.com/bernardokcosta/veyvox/releases/tag/v${latest}"
    echo -e "  To update:   ${BOLD}./update.sh${NC}"
  fi
  echo ""
  info "Nothing was changed."
}

confirm() {
  local answer
  if [[ "$ASSUME_YES" == true ]]; then
    return 0
  fi
  if [[ ! -t 0 ]]; then
    error "Nobody is here to ask. Run ./update.sh --yes"
    return 1
  fi

  echo ""
  if is_from_1x; then
    echo "This moves the instance from Veyvox 1.x to a new server. People are disconnected"
    echo "while the database is converted, usually for less than a minute. Accounts, messages,"
    echo "files and sign-ins stay. The old database is kept as it is."
  else
    echo "This copies the database, gets the newest version and restarts the server. People"
    echo "are disconnected for a few seconds."
  fi
  read -rp "Go on? [y/N] " answer || answer=""
  if [[ "${answer,,}" != y ]]; then
    echo "Nothing was changed."
    exit 0
  fi
}

# ── Steps ───────────────────────────────────────────────────

# Gets the newest scripts and Compose files, and goes on with the newest update.sh. Git
# itself refuses to overwrite local changes, and then the image is updated anyway.
refresh_files() {
  local before options=(--yes --after-pull)
  step "Getting the newest files"
  before="$(as_owner git rev-parse HEAD 2>/dev/null || true)"

  if [[ ! -e .git || -z "$before" ]]; then
    info "This is no git checkout, so only the image is updated."
    return 0
  fi
  if ! as_owner git pull --ff-only; then
    warn "They could not be fetched, see above. Your files were not touched, and only the"
    warn "image is updated. If changes of your own are in the way: git stash, git pull"
    warn "--ff-only, git stash pop, and run this again."
    return 0
  fi
  if [[ "$(as_owner git rev-parse HEAD)" == "$before" ]]; then
    success "They are up to date"
    return 0
  fi

  if [[ "$DO_BACKUP" == false ]]; then
    options+=(--no-backup)
  fi
  exec ./update.sh "${options[@]}"
}

# Goes from a version that is not finished to the next one. Such an instance names its
# version in .env and has the files of that version, so both have to change.
follow_early_versions() {
  local pinned newest
  pinned="$(env_val VEYVOX_IMAGE_TAG)"
  # Who comes from 1.x gets the version that they chose, and the next one with the next update.
  if is_from_1x || ! is_early "$pinned"; then
    return 0
  fi

  step "Looking for a version after $pinned"
  newest="$(version_after "$pinned")"
  if [[ -z "$newest" ]]; then
    warn "GitHub did not answer, so nobody knows whether there is one."
    return 0
  fi
  if [[ "$(printf '%s\n' "$pinned" "$newest" | newest_version)" == "$pinned" ]]; then
    success "There is none"
    return 0
  fi

  info "$newest is there"
  export VEYVOX_PREVIOUS_TAG="$pinned"
  VEYVOX_PREVIOUS_FILES="$(as_owner git symbolic-ref --quiet --short HEAD 2>/dev/null ||
    as_owner git rev-parse HEAD 2>/dev/null || true)"
  export VEYVOX_PREVIOUS_FILES
  if is_early "$newest"; then
    set_env_val VEYVOX_IMAGE_TAG "$newest"
  else
    set_env_val VEYVOX_IMAGE_TAG
  fi
  if [[ -n "$VEYVOX_PREVIOUS_FILES" ]] && ! get_files_of "$newest"; then
    warn "Its files could not be fetched, see above, so only the image is updated."
    return 0
  fi

  if [[ "$DO_BACKUP" == false ]]; then
    exec ./update.sh --yes --after-pull --no-backup
  fi
  exec ./update.sh --yes --after-pull
}

get_files_of() {
  as_owner git fetch --quiet --tags origin || return 1
  if is_early "$1"; then
    as_owner git checkout --quiet "v$1"
  else
    as_owner git checkout --quiet master && as_owner git pull --quiet --ff-only
  fi
}

# Undoes follow_early_versions, after the update did not work.
stay_on_early_version() {
  if [[ -z "${VEYVOX_PREVIOUS_TAG:-}" ]]; then
    return 0
  fi
  set_env_val VEYVOX_IMAGE_TAG "$VEYVOX_PREVIOUS_TAG"
  if [[ -n "${VEYVOX_PREVIOUS_FILES:-}" ]]; then
    as_owner git checkout --quiet "$VEYVOX_PREVIOUS_FILES" || true
  fi
}

put_previous_image_back() {
  local reference="$1" image="$2"
  echo ""
  warn "Going back to the image from before."
  if [[ -n "${VEYVOX_PREVIOUS_TAG:-}" ]]; then
    stay_on_early_version
    reference="$(image_reference)"
  fi
  if ! "${DOCKER[@]}" tag "${image#sha256:}" "$reference" ||
     ! "${COMPOSE[@]}" up -d --no-deps "$SERVICE"; then
    error "That failed. By hand:"
    error "  docker tag ${image#sha256:} $reference && docker compose up -d $SERVICE"
    return 0
  fi

  if wait_until_healthy "$CONTAINER" "$HEALTH_TIMEOUT"; then
    success "Version ${CURRENT_VERSION:-from before} runs again"
    warn "$reference means the previous image on this machine now. The next ./update.sh"
    warn "gets the newest one again."
  else
    error "It does not become healthy either. If the new version had changed the database"
    error "already, the copy from before that is in data/backups/: ./restore.sh"
  fi
}

update_server() {
  local reference previous fetched running version
  previous="$(container_field "$CONTAINER" '{{.Image}}')"
  reference="$(image_reference)"
  if [[ -z "$previous" || -z "$reference" ]]; then
    error "It is not clear which image runs here, so there would be no way back."
    return 1
  fi

  if [[ "$DO_BACKUP" == true ]]; then
    step "Copying the database"
    if ! ./backup.sh; then
      report backup
      error "That failed, so nothing was changed."
      return 1
    fi
  fi

  step "Getting the new image"
  if ! fetch_image "$(install_channel)"; then
    report download
    error "That failed. Nothing was restarted, and the instance is as it was."
    return 1
  fi
  fetched="$("${DOCKER[@]}" image inspect --format '{{.Id}}' "$reference" 2>/dev/null || true)"
  if [[ -z "$fetched" ]]; then
    error "The new image cannot be found under $reference. Nothing was restarted."
    return 1
  fi
  if [[ "$fetched" == "$previous" ]]; then
    success "This is the newest image already. Nothing to restart."
    if [[ "$reference" == *:latest ]] || is_early "$(env_val VEYVOX_IMAGE_TAG)"; then
      report download
    else
      report pinned
    fi
    return 0
  fi

  step "Restarting the server"
  if ! "${COMPOSE[@]}" up -d --no-deps "$SERVICE" ||
     ! wait_until_healthy "$CONTAINER" "$HEALTH_TIMEOUT"; then
    error "The new version does not become healthy."
    explain_failure "$CONTAINER"
    report unhealthy
    put_previous_image_back "$reference" "$previous"
    return 1
  fi

  # Healthy, but still the old program, would be a failed update.
  running="$(container_field "$CONTAINER" '{{.Image}}')"
  if [[ "$running" != "$fetched" ]]; then
    error "The server is healthy, but it does not run the new image."
    report unhealthy
    put_previous_image_back "$reference" "$previous"
    return 1
  fi

  version="$(running_version)"
  if [[ "$version" == "$CURRENT_VERSION" ]]; then
    success "Updated to a newer build of version $version"
  else
    success "Updated from ${CURRENT_VERSION:-an unknown version} to $version"
  fi
  "${DOCKER[@]}" image prune -f >/dev/null 2>&1 || true
}

# ── The update ──────────────────────────────────────────────

connect_to_docker
require_installation
CURRENT_VERSION="$(running_version)"
info "Veyvox ${CURRENT_VERSION:-(unknown version)} is here"

if [[ "$MODE" == check ]]; then
  check_for_release
  exit 0
fi

if [[ "$AFTER_PULL" == false ]]; then
  confirm
  follow_early_versions
  refresh_files
fi
require_service

if is_from_1x; then
  move_from_1x "$(install_channel)" "$DO_BACKUP"
elif ! update_server; then
  stay_on_early_version
  exit 1
fi

if ! bash scripts/ops/updater.sh install; then
  warn "Updates cannot be started from the administration, see above. Everything else is well."
fi
