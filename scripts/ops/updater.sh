#!/usr/bin/env bash
# ============================================================
# Veyvox — the updater
# ============================================================
# Lets the administration of Veyvox start ./update.sh, and Veyvox update itself.
#
# The server runs in a container and cannot control Docker: who can do that is root on
# this machine, and the server opens files that strangers send. So the server only leaves a
# file, data/update-request, with nothing in it. systemd sees it and starts this script,
# which finds out by itself what the newest version is. What it says about it goes to
# updater/status.json, where the server can read and not write.
#
#   updater.sh install   Let systemd wait for requests. update.sh and install.sh do it.
#   updater.sh remove    Undo that.
#   updater.sh run       What systemd starts.
#
# VEYVOX_UPDATER=false in .env keeps it away.
# ============================================================

set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
# shellcheck source=scripts/ops/common.sh
source scripts/ops/common.sh

UNIT="veyvox-updater"
UNITS="${SYSTEMD_UNITS:-/etc/systemd/system}"
# Is there only where systemd runs.
SYSTEMD_RUNNING="${SYSTEMD_RUNNING:-/run/systemd/system}"
REQUEST="data/update-request"
STATUS="updater/status.json"
REASON="updater/reason"

say_state() {
  local state="$1" reason="${2:-}"
  if [[ -n "$reason" ]]; then
    reason="\"$reason\""
  fi
  printf '{"state":"%s","reason":%s,"at":%s000}\n' "$state" "${reason:-null}" "$(date +%s)" > "$STATUS.new"
  chmod 644 "$STATUS.new"
  mv -f "$STATUS.new" "$STATUS"
}

# A unit file. systemd takes % for the beginning of a name of its own.
unit() {
  local directory="${PWD//%/%%}"
  if [[ "$1" == path ]]; then
    cat << EOF
# Written by scripts/ops/updater.sh of Veyvox.
[Unit]
Description=Waits until somebody wants to update Veyvox

[Path]
PathExists=$directory/$REQUEST

[Install]
WantedBy=multi-user.target
EOF
  else
    cat << EOF
# Written by scripts/ops/updater.sh of Veyvox.
[Unit]
Description=Updates Veyvox
Wants=network-online.target
After=network-online.target docker.service

[Service]
Type=oneshot
WorkingDirectory=$directory
Environment=HOME=/root
ExecStart=/usr/bin/env bash scripts/ops/updater.sh run
TimeoutStartSec=3h
EOF
  fi
}

# Runs this again as root, which only root can do without being asked.
become_root() {
  if [[ "$EUID" == 0 || -n "${SYSTEMD_UNITS:-}" ]]; then
    return 0
  fi
  if [[ -t 0 ]]; then
    exec sudo --preserve-env=SYSTEMD_RUNNING bash scripts/ops/updater.sh "$1"
  fi
  exec sudo -n --preserve-env=SYSTEMD_RUNNING bash scripts/ops/updater.sh "$1"
}

# Whether systemd waits for requests already, as this version wants it.
is_installed() {
  local kind
  for kind in service path; do
    if [[ "$(cat "$UNITS/$UNIT.$kind" 2>/dev/null || true)" != "$(unit "$kind")" ]]; then
      return 1
    fi
  done
  [[ -e "$STATUS" ]]
}

install_updater() {
  local kind
  if [[ "$(env_val VEYVOX_UPDATER)" == false ]]; then
    remove_updater
    return 0
  fi
  if [[ ! -d "$SYSTEMD_RUNNING" ]]; then
    info "There is no systemd here, so updates are started with ./update.sh only."
    return 0
  fi

  if is_installed; then
    return 0
  fi

  become_root install
  mkdir -p updater
  for kind in service path; do
    unit "$kind" > "$UNITS/$UNIT.$kind"
  done
  systemctl daemon-reload
  systemctl enable --quiet "$UNIT.path"
  systemctl restart "$UNIT.path"
  success "Updates can be started from the administration now"
  # While an update runs, that is what the status says.
  if [[ ! -e "$STATUS" ]]; then
    say_state ready
  fi
}

remove_updater() {
  if [[ ! -e "$UNITS/$UNIT.path" ]]; then
    return 0
  fi
  become_root remove
  systemctl disable --quiet --now "$UNIT.path" || true
  rm -f "$UNITS/$UNIT.path" "$UNITS/$UNIT.service" "$STATUS"
  systemctl daemon-reload
  success "Updates can no longer be started from the administration"
}

run_update() {
  local reason
  mkdir -p updater
  say_state running
  # Whatever the server made of it. Gone before the update, or systemd would start again.
  rm -rf -- "$REQUEST"
  rm -f "$REASON"

  if VEYVOX_UPDATE_REPORT="$PWD/$REASON" ./update.sh --yes < /dev/null; then
    reason="$(cat "$REASON" 2>/dev/null || true)"
  else
    reason="$(cat "$REASON" 2>/dev/null || true)"
    reason="${reason:-other}"
  fi
  rm -f "$REASON"
  if [[ -n "$reason" ]]; then
    say_state failed "$reason"
  else
    say_state done
  fi
}

# In one piece, because an update replaces this file while it runs.
main() {
  case "${1:-}" in
    install) install_updater ;;
    remove)  remove_updater ;;
    run)     run_update ;;
    *)
      error "Usage: scripts/ops/updater.sh install | remove | run"
      return 1
      ;;
  esac
}

main "$@"
exit
