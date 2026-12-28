# shellcheck shell=bash
# Takes an instance of Veyvox 1.x over to this version. Needs common.sh.
#
# The server of 1.x ran in a container called `backspace`, with LiveKit next to it and
# its database in data/backspace.db. That database and those containers stay as they are
# until the new server is well, so at every point one of the two can run:
#
#   the old server runs            what it writes counts. Nothing is lost by starting over
#   it is stopped, still there     the new one starts, or has started
#   it is gone                     done
#
# Running ./update.sh again goes on from wherever it ended.

OLD_CONTAINER="backspace"
OLD_VOICE_CONTAINER="livekit"
OLD_IMAGE="ghcr.io/bernardokcosta/backspace"
OLD_DATABASE="data/backspace.db"
ENV_COPY=".env.1.x"
# A desktop computer converts a million messages in 10 seconds. A small one with a slow
# disk and years of them gets an hour.
CONVERSION_TIMEOUT=3600
OLD_HEALTH_TIMEOUT=180

is_from_1x() {
  [[ -n "$(container_state "$OLD_CONTAINER")" ]]
}

is_old_server_running() {
  [[ "$(container_state "$OLD_CONTAINER")" == running ]]
}

# ── .env ────────────────────────────────────────────────────

# What a line of .env of 1.x is now. Prints nothing for a line that goes away: LiveKit
# and its keys, the image of 1.x, and what has its new name already.
new_env_line() {
  local line="$1" name value profile profiles kept=""

  if [[ "$line" =~ ^LIVEKIT_ || "$line" =~ ^#.*(LiveKit|LIVEKIT_|COMPOSE_PROFILES=voice) ]]; then
    return
  fi

  if [[ "$line" == COMPOSE_PROFILES=* ]]; then
    IFS=',' read -ra profiles <<< "${line#*=}"
    for profile in "${profiles[@]}"; do
      if [[ "$profile" != voice ]]; then
        kept+="${kept:+,}$profile"
      fi
    done
    if [[ -n "$kept" ]]; then
      printf 'COMPOSE_PROFILES=%s\n' "$kept"
    fi
    return
  fi

  if [[ "$line" =~ ^(#\ ?)?BACKSPACE_([A-Z_]+)=(.*)$ ]]; then
    name="VEYVOX_${BASH_REMATCH[2]}"
    value="${BASH_REMATCH[3]}"
    if [[ "$name" == VEYVOX_IMAGE && "$value" == "$OLD_IMAGE" ]]; then
      return
    fi
    if [[ -z "${BASH_REMATCH[1]}" && -n "$(env_val "$name")" ]]; then
      return
    fi
    printf '%s%s=%s\n' "${BASH_REMATCH[1]}" "$name" "$value"
    return
  fi

  printf '%s\n' "$line"
}

# Brings .env up to date in place. The file as it was stays in .env.1.x, which going
# back needs. Doing it twice changes nothing.
migrate_env() {
  local line
  if [[ ! -e "$ENV_COPY" ]]; then
    cp -p .env "$ENV_COPY.partial"
    mv "$ENV_COPY.partial" "$ENV_COPY"
  fi
  if ! grep -qE '^(BACKSPACE_|LIVEKIT_|COMPOSE_PROFILES=(.*,)?voice(,|$))' .env; then
    return 0
  fi

  # A copy first, so that the new file has the owner and the permissions of the old one.
  cp -p .env .env.new
  while IFS= read -r line || [[ -n "$line" ]]; do
    new_env_line "$line"
  done < .env > .env.new
  mv .env.new .env
  success ".env is up to date. As it was, it is in $ENV_COPY"
}

# A tag of 1.x says which version to stay on, and there is no new server under it.
refuse_old_tag() {
  local tag
  tag="$(env_val BACKSPACE_IMAGE_TAG)"
  if [[ "$tag" =~ ^v?[01](\.|$) ]]; then
    error "BACKSPACE_IMAGE_TAG=$tag in .env keeps this instance on that version."
    error "To move on, delete that line and run ./update.sh again. Nothing was changed."
    return 1
  fi
}

# ── Before anything stops ───────────────────────────────────

refuse_other_directory() {
  local data
  # shellcheck disable=SC2016 # a Go template
  data="$(container_field "$OLD_CONTAINER" '{{range .Mounts}}{{if eq .Destination "/app/data"}}{{.Source}}{{end}}{{end}}')"
  if [[ -n "$data" && ! "$data" -ef data ]]; then
    error "The running server has its data in $data, not in $PWD/data."
    error "Run ./update.sh in the directory it was installed in. Nothing was changed."
    return 1
  fi
}

# Two servers on one database would each miss what the other writes.
remove_early_server() {
  if [[ -z "$(container_state "$CONTAINER")" ]]; then
    return 0
  fi
  if is_healthy "$CONTAINER"; then
    error "The old server and the new one both run here, each with a database of its own."
    error "Find out which one people used last, and remove the other one:"
    error "  docker rm -f $OLD_CONTAINER   or   docker rm -f $CONTAINER"
    error "Then run ./update.sh again. Nothing was changed."
    return 1
  fi

  info "Removing a new server that was started too early and waits for the old one to stop."
  "${DOCKER[@]}" rm -f "$CONTAINER" >/dev/null
}

# Uses the new image, so this also shows that it runs on this machine.
check_old_database() {
  local answer
  info "Checking the database with the new version..."
  answer="$("${DOCKER[@]}" run --rm --network none --user "$RUN_AS" -v "$PWD/data:/app/data" \
    "$(image_reference)" veyvox check /app/data/backspace.db)" || true
  if [[ "$answer" == legacy ]]; then
    success "It can be converted"
    return 0
  fi

  if [[ -n "$answer" ]]; then
    error "It answered: $answer"
  fi
  error "The new version cannot use the database. Nothing was stopped."
  error "If it is of a version before 1.18.3, update to 1.18.7 first:"
  error "  git fetch --tags && git checkout v1.18.7 && cp $ENV_COPY .env"
  error "  sed -i '/^BACKSPACE_INSTALL_CHANNEL=/d' .env"
  error "  echo BACKSPACE_INSTALL_CHANNEL=source >> .env    # nobody serves that image any more"
  error "  ./update.sh"
  error "  git checkout master && ./update.sh"
  return 1
}

require_space() {
  local needed available
  needed="$(du -ck "$OLD_DATABASE" "$OLD_DATABASE-wal" 2>/dev/null | tail -1 | cut -f1)"
  available="$(df -Pk data | tail -1 | awk '{print $4}')"
  if (( available < ${needed:-0} )); then
    error "Converting needs $(( needed / 1024 + 1 )) MB in data/, and only $(( available / 1024 )) MB are free."
    error "Nothing was stopped."
    return 1
  fi
}

# ── Changing over ───────────────────────────────────────────

stop_old_servers() {
  local container
  for container in "$OLD_CONTAINER" "$OLD_VOICE_CONTAINER"; do
    if is_ours "$container"; then
      "${DOCKER[@]}" stop --time 30 "$container" >/dev/null || return 1
    fi
  done
}

# LiveKit is a common program. Only the one that was started with the old server goes.
is_ours() {
  local label='{{index .Config.Labels "com.docker.compose.project"}}'
  [[ -n "$(container_state "$1")" &&
     "$(container_field "$1" "$label")" == "$(container_field "$OLD_CONTAINER" "$label")" ]]
}

go_back_to_1x() {
  warn "Going back to the version you had."
  "${DOCKER[@]}" rm -f "$CONTAINER" >/dev/null 2>&1 || true
  if ! put_database_aside; then
    warn "data/veyvox.db is still there. The next ./update.sh moves it to data/backups/."
  fi

  if is_ours "$OLD_VOICE_CONTAINER"; then
    "${DOCKER[@]}" start "$OLD_VOICE_CONTAINER" >/dev/null || true
  fi
  if "${DOCKER[@]}" start "$OLD_CONTAINER" >/dev/null &&
     wait_until_healthy "$OLD_CONTAINER" "$OLD_HEALTH_TIMEOUT"; then
    success "The old server runs again, with everything it had. Its database was only read."
    info "Run ./update.sh again once the reason above is dealt with. Until then do not"
    info "use 'docker compose' here: the files in this directory are of the new version."
  else
    error "The old server does not start either. Its data is untouched. See:"
    error "  docker logs $OLD_CONTAINER"
  fi
}

remove_old_servers() {
  local container
  for container in "$OLD_VOICE_CONTAINER" "$OLD_CONTAINER"; do
    if is_ours "$container"; then
      "${DOCKER[@]}" rm "$container" >/dev/null
    fi
  done
}

say_what_changed() {
  local media game stun
  media="$(env_val MEDIA_PORT)"
  game="$(env_val GAME_PORT)"
  stun="$(env_val GAME_STUN_PORT)"
  echo ""
  success "This instance runs Veyvox $("${DOCKER[@]}" exec "$CONTAINER" veyvox version 2>/dev/null || true)"
  echo ""
  echo -e "  ${BOLD}Open these ports${NC} in the firewall of your provider and forward them on your router:"
  echo "    ${media:-50000}/UDP and ${media:-50000}/TCP   voice, video and screen share"
  echo "    ${game:-7777}/UDP                real-time games"
  echo "    ${stun:-7778}/UDP                optional: games that connect players directly"
  echo "  The ones LiveKit used can be closed: 3478/UDP, 7881/TCP and 50001-60000/UDP."
  echo ""
  echo "  They do not go through a tunnel, a proxy or Cloudflare. If DOMAIN leads to one of"
  echo "  those, set MEDIA_PUBLIC_HOST and GAME_PUBLIC_HOST in .env, see .env.example."
  echo ""
  echo "  Your old database is still in $OLD_DATABASE and your old settings are in"
  echo "  $ENV_COPY. How to go back is in docs/systems/deployment.md, \"From 1.x\"."
  echo ""
}

# Moves the instance. $1 is how it gets its image, $2 whether to make a copy first.
move_from_1x() {
  local channel="$1" with_backup="$2" project stopped_here=false
  step "Moving from Veyvox 1.x"

  refuse_other_directory || return 1
  refuse_old_tag || return 1
  # The network, and with it the way from Caddy to the server, belongs to the project.
  project="$(container_field "$OLD_CONTAINER" '{{index .Config.Labels "com.docker.compose.project"}}')"
  if [[ -n "$project" ]]; then
    COMPOSE+=(--project-name "$project")
  fi

  case "$(container_state "$OLD_CONTAINER")" in
    restarting|paused)
      error "The old server is neither running nor stopped. See: docker logs $OLD_CONTAINER"
      error "Repair it, or stop it with: docker stop $OLD_CONTAINER. Then run ./update.sh again."
      return 1
      ;;
  esac

  if is_old_server_running; then
    remove_early_server || return 1
    if [[ "$with_backup" == true ]] && ! ./backup.sh; then
      error "The backup failed, so nothing was changed."
      return 1
    fi
    migrate_env
    if ! fetch_image "$channel"; then
      error "There is no new image, so nothing was stopped. The old server runs on."
      return 1
    fi
    check_old_database || return 1
    require_space || return 1
    # One that an earlier attempt left does not have what the old server wrote since.
    put_database_aside || return 1

    step "Changing over"
    stopped_here=true
    if ! stop_old_servers; then
      error "The old server could not be stopped."
      go_back_to_1x
      return 1
    fi
  else
    info "The old server is stopped, so an earlier run did not finish. Going on from there."
    migrate_env
    # LiveKit may still run, and it may have the port for voice.
    stop_old_servers || return 1
    # Somebody went back to the old server for a while, so its database is the newer one.
    if [[ "$OLD_DATABASE" -nt data/veyvox.db && "$OLD_DATABASE" -nt data/veyvox.db-wal ]] &&
       [[ -z "$(container_state "$CONTAINER")" ]]; then
      put_database_aside || return 1
    fi
  fi

  # --no-deps and one name: nothing else in this project is touched.
  if ! "${COMPOSE[@]}" up -d --no-deps "$SERVICE"; then
    error "The new server could not be started."
  else
    info "Waiting for the new server, which converts the database first..."
    if wait_until_healthy "$CONTAINER" "$CONVERSION_TIMEOUT"; then
      remove_old_servers
      say_what_changed
      return 0
    fi
    error "The new server is not well."
    explain_failure "$CONTAINER"
  fi

  if [[ "$stopped_here" == true ]]; then
    go_back_to_1x
  else
    # It may have been in use since, so this is not for a script to decide.
    error "Nothing was undone, and the old server is still there, stopped. Deal with the"
    error "reason above and run ./update.sh again, or go back as docs/systems/deployment.md"
    error "says under \"From 1.x\"."
  fi
  return 1
}

# ── The update.sh of 1.x ────────────────────────────────────

# That script pulls the new files, calls ./backup.sh, which is a new one by then, and
# asks Compose for the service `backspace`, which is not there any more. It would stop
# and say that nothing was changed. So backup.sh lets the new update.sh do the rest and
# ends the old one.
take_over_from_old_update() {
  local caller result=0
  caller="$(tr '\0' ' ' 2>/dev/null < "/proc/$PPID/cmdline" || true)"
  if [[ -n "${VEYVOX_UPDATE:-}" || "$caller" != *update.sh* ]]; then
    return 0
  fi

  echo ""
  info "The new version of update.sh goes on from here."
  ./update.sh --yes --no-backup --after-pull || result=$?
  info "The old update.sh is ended now. If your shell says \"Terminated\", that is why."
  kill "$PPID"
  exit "$result"
}
