#!/usr/bin/env bash
# ============================================================
# Veyvox — installer
# ============================================================
# Sets up Veyvox on a Linux server in one of three ways, and finds out which one fits:
#
#   allinone  The Caddy that comes with it has ports 80 and 443 and takes care of HTTPS.
#             The simplest way, if those ports are free.
#   proxy     You have a reverse proxy already (nginx, Traefik, Caddy, Nginx Proxy
#             Manager, SWAG…). Veyvox listens on 127.0.0.1:APP_PORT, and this prints
#             what to paste into the proxy.
#   tunnel    A tunnel leads here (Cloudflare Tunnel, Tailscale…). Like proxy. Voice,
#             video and real-time games do not go through a tunnel: they need an address
#             that reaches this machine directly.
#
# Usage:
#   ./install.sh                    Asks for what it needs to know.
#
#   Or give the answers, any or all of them:
#     DOMAIN=chat.example.com \
#     DEPLOY_MODE=allinone|proxy|tunnel \
#     APP_PORT=8080 \                 # proxy and tunnel only
#     PUBLIC_HOST=192.0.2.1 \         # reaches this machine directly, if DOMAIN does not
#     ./install.sh
#
#   VEYVOX_BUILD=true ./install.sh  Builds the image from this directory instead of
#                                   pulling it, for changes of your own.
#
# An instance of Veyvox 1.x is brought here by ./update.sh.
# ============================================================

set -euo pipefail
cd "$(dirname "$0")"
# shellcheck source=scripts/ops/common.sh
source scripts/ops/common.sh
# shellcheck source=scripts/ops/from-1.x.sh
source scripts/ops/from-1.x.sh

# ── Phase 1: Prerequisites ─────────────────────────────────

step "Checking prerequisites"

if [[ "$(uname -s)" != "Linux" ]]; then
  error "Veyvox production deployment requires Linux."
  error "Detected: $(uname -s)"
  error "For development, use: pnpm dev"
  exit 1
fi
success "Linux detected"

# Check Docker
if ! command -v docker &>/dev/null; then
  warn "Docker is not installed."
  # `|| yn=""` so an EOF (non-interactive / piped stdin) doesn't trip `set -e`;
  # an empty answer then falls through to the [Y/n] default of installing.
  read -rp "Install Docker now? [Y/n] " yn || yn=""
  if [[ "${yn,,}" == "n" ]]; then
    error "Docker is required. Install it and re-run this script."
    exit 1
  fi
  info "Installing Docker via official script (pinned commit + SHA-256 verified)..."
  docker_install_tmp="$(mktemp)"
  curl -fsSL https://raw.githubusercontent.com/docker/docker-install/ada7a567e59b3935bd601bb21e422da50e80e376/install.sh -o "$docker_install_tmp"
  echo "2b102d809152ea157a59f171319f489d971273b2d26dd7e9a6d1d737ce89289d  $docker_install_tmp" | sha256sum -c - >/dev/null
  LOAD_SCRIPT_COMMIT_SHA="ada7a567e59b3935bd601bb21e422da50e80e376" sh "$docker_install_tmp"
  rm -f "$docker_install_tmp"
  sudo systemctl enable --now docker 2>/dev/null || true
  # Resolve the current user via `id -un`, not $USER: under `set -u`, $USER is
  # not guaranteed to be set (sudo, `su` without -l, cron, some `docker exec`
  # contexts) and an unset reference would abort the script right after Docker
  # was installed, leaving it half-configured.
  run_user="$(id -un)"
  sudo usermod -aG docker "$run_user"
  warn "Added $run_user to docker group. You may need to log out and back in."
fi
connect_to_docker
success "Docker and Docker Compose"

# Starting a second server next to the old one would leave two databases.
if is_from_1x; then
  error "This is an instance of Veyvox 1.x. ./update.sh brings it to this version and keeps"
  error "everything. Nothing was changed."
  exit 1
fi

# ── Port helpers ────────────────────────────────────────────
# A host port can be held in two ways this installer must detect:
#   1. A normal listening socket (host process)          → visible via `ss -tln`.
#   2. A Docker-published port. With the userland proxy *disabled*
#      (`userland-proxy: false`, common on tuned hosts), Docker DNATs the port
#      with iptables and there is NO listening socket for `ss` to see. So we must
#      also consult `docker ps` — otherwise a box whose Caddy already owns 80/443
#      via iptables would be misreported as "ports free".

# grep reads to the end here, without -q: ending early ends the command before it too, and
# `set -o pipefail` takes that for "not found".

# Does any running container publish this host port? (matches "…:<port>->" in the
# Ports column; the ":" before the port and "->" after pin it to the HOST port,
# so :80 doesn't match :8080 and never matches the container-side port.)
docker_publishes_port() {
  "${DOCKER[@]}" ps --format '{{.Names}} {{.Ports}}' 2>/dev/null | grep -E ":${1}->" > /dev/null
}

# Same, but ignore Veyvox's own container (used when re-running on a host that
# already runs this instance — its published port must not count as a conflict).
docker_publishes_port_other() {
  "${DOCKER[@]}" ps --format '{{.Names}} {{.Ports}}' 2>/dev/null \
    | grep -vE "^${CONTAINER} " | grep -E ":${1}->" > /dev/null
}

# Is the port in use by anything (host socket OR any container)?
port_in_use() {
  local port=$1
  if ss -tuln 2>/dev/null | grep -E ":${port}[[:space:]]" > /dev/null; then
    return 0
  fi
  docker_publishes_port "$port"
}

# In use by something OTHER than our own Veyvox container?
port_in_use_by_other() {
  local port=$1
  if ss -tuln 2>/dev/null | grep -E ":${port}[[:space:]]" > /dev/null; then
    return 0
  fi
  docker_publishes_port_other "$port"
}

# Best-effort human description of what holds a port (for helpful warnings).
port_holder() {
  local port=$1 holder=""
  holder=$("${DOCKER[@]}" ps --format '{{.Names}} {{.Ports}}' 2>/dev/null \
    | grep -E ":${port}->" | awk '{print $1}' | head -1 || true)
  if [[ -n "$holder" ]]; then
    echo "docker container '$holder'"
    return
  fi
  holder=$(ss -tlnp 2>/dev/null | grep -E ":${port}[[:space:]]" \
    | grep -oP 'users:\(\("\K[^"]+' | head -1 || true)
  echo "${holder:-another process}"
}

# ── openssl (needed for secret generation) ──────────────────
if ! command -v openssl &>/dev/null; then
  error "openssl is required for generating secrets."
  error "Install: sudo apt-get install openssl"
  exit 1
fi

# Disk space check
available_kb=$(df -k . 2>/dev/null | tail -1 | awk '{print $4}' || true)
if [[ -n "$available_kb" ]] && (( available_kb < 3000000 )); then
  warn "Low disk space: $((available_kb / 1024))MB available (recommend 3GB+)"
  warn "Building from source needs far more than pulling the image."
else
  success "Disk space OK"
fi

# ── Phase 2: Configuration ─────────────────────────────────

step "Configuration"

# Detect existing installation
if [[ -f .env ]]; then
  info "Existing .env detected — secrets and settings will be preserved."
fi

# A setting: from the environment, else from .env as it was, else a default.
setting() {
  local name="$1" default="${2:-}" old
  old="$(env_val "$name")"
  printf '%s' "${!name:-${old:-$default}}"
}

# ── Deployment mode ─────────────────────────────────────────
# Precedence: explicit DEPLOY_MODE env → existing .env → auto-detect + prompt.
# Auto-detect never dead-ends: if 80/443 are taken, All-in-One is simply off the
# menu and we steer the operator to proxy/tunnel instead.

existing_mode=$(env_val DEPLOY_MODE)
CADDY_RUNNING=false
if "${DOCKER[@]}" ps --format '{{.Names}}' 2>/dev/null | grep '^caddy$' > /dev/null; then
  CADDY_RUNNING=true
fi

port80_free=true; port443_free=true
port_in_use 80  && port80_free=false
port_in_use 443 && port443_free=false

choose_mode_interactively() {
  # Writes the chosen mode to the global DEPLOY_MODE.
  local choice=""
  if [[ "$port80_free" == true && "$port443_free" == true ]]; then
    echo "  Ports 80 and 443 are free — All-in-One (bundled Caddy + auto-HTTPS) is available."
    echo ""
    echo "  How do you want to expose Veyvox?"
    echo -e "    ${BOLD}1)${NC} All-in-One — bundled Caddy handles HTTPS for you   ${GREEN}(recommended)${NC}"
    echo -e "    ${BOLD}2)${NC} Behind my own reverse proxy (nginx, Traefik, Caddy, Nginx Proxy Manager, SWAG…)"
    echo -e "    ${BOLD}3)${NC} Behind a tunnel (Cloudflare Tunnel, Tailscale…)"
    echo ""
    read -rp "  Choice [1]: " choice || choice=""
    case "${choice:-1}" in
      1) DEPLOY_MODE=allinone ;;
      2) DEPLOY_MODE=proxy ;;
      3) DEPLOY_MODE=tunnel ;;
      *) DEPLOY_MODE=allinone ;;
    esac
  else
    warn "Ports 80/443 are already in use on this host:"
    [[ "$port80_free"  == false ]] && echo "      80  → held by $(port_holder 80)"
    [[ "$port443_free" == false ]] && echo "      443 → held by $(port_holder 443)"
    echo ""
    info "All-in-One needs 80 and 443 free, so it's unavailable here."
    info "That's fine — run Veyvox behind what already owns those ports:"
    echo ""
    echo -e "    ${BOLD}1)${NC} Behind my own reverse proxy (nginx, Traefik, Caddy, Nginx Proxy Manager, SWAG…)   ${GREEN}(recommended)${NC}"
    echo -e "    ${BOLD}2)${NC} Behind a tunnel (Cloudflare Tunnel, Tailscale…)"
    echo -e "    ${BOLD}3)${NC} Nothing yet — I'll free 80/443 and use All-in-One (exit so I can do that)"
    echo ""
    read -rp "  Choice [1]: " choice || choice=""
    case "${choice:-1}" in
      1) DEPLOY_MODE=proxy ;;
      2) DEPLOY_MODE=tunnel ;;
      3)
        error "Free ports 80 and 443, then re-run ./install.sh for All-in-One mode."
        exit 1
        ;;
      *) DEPLOY_MODE=proxy ;;
    esac
  fi
}

if [[ -n "${DEPLOY_MODE:-}" ]]; then
  info "Deployment mode: ${DEPLOY_MODE} (from environment)"
elif [[ -n "$existing_mode" ]]; then
  DEPLOY_MODE="$existing_mode"
  info "Deployment mode: ${DEPLOY_MODE} (from existing .env)"
  info "To switch modes, re-run with DEPLOY_MODE=allinone|proxy|tunnel."
elif [[ -t 0 ]]; then
  echo ""
  choose_mode_interactively
else
  # Non-interactive with no DEPLOY_MODE: pick a safe, never-dead-end default.
  if [[ "$port80_free" == true && "$port443_free" == true ]]; then
    DEPLOY_MODE=allinone
  else
    DEPLOY_MODE=proxy
    warn "Ports 80/443 are in use and no DEPLOY_MODE was given — defaulting to 'proxy'."
  fi
  info "Deployment mode: ${DEPLOY_MODE} (auto-detected)"
fi

case "$DEPLOY_MODE" in
  allinone|proxy|tunnel) ;;
  *)
    error "Invalid DEPLOY_MODE='${DEPLOY_MODE}'. Use allinone, proxy, or tunnel."
    exit 1
    ;;
esac

# All-in-One requires 80/443 — but a re-run over an existing All-in-One instance
# legitimately finds *its own* Caddy holding them (an upgrade), which is fine.
if [[ "$DEPLOY_MODE" == "allinone" ]]; then
  if [[ "$CADDY_RUNNING" == true ]]; then
    success "Caddy is already running (All-in-One upgrade)"
  elif [[ "$port80_free" == false || "$port443_free" == false ]]; then
    error "All-in-One mode needs ports 80 and 443 free, but:"
    [[ "$port80_free"  == false ]] && error "  80  is held by $(port_holder 80)"
    [[ "$port443_free" == false ]] && error "  443 is held by $(port_holder 443)"
    error "Free them, or re-run with DEPLOY_MODE=proxy (or =tunnel) to run behind them."
    exit 1
  else
    success "Ports 80 and 443 are available"
  fi
fi

# In proxy/tunnel mode, layer the proxy override so Caddy is dropped and the app
# is published on a loopback port. Compose reads COMPOSE_FILE (from the shell and
# from .env) to pick up both files for every command — the operator never needs
# to remember `-f` flags afterwards.
if [[ "$DEPLOY_MODE" == "proxy" || "$DEPLOY_MODE" == "tunnel" ]]; then
  export COMPOSE_FILE="docker-compose.yml:docker-compose.proxy.yml"
else
  unset COMPOSE_FILE 2>/dev/null || true
fi

# ── Domain ──────────────────────────────────────────────────
# Required in every mode: it's the public hostname clients use and it drives the
# public URLs. In proxy/tunnel mode TLS is terminated at
# your edge, but the app still advertises https://DOMAIN.

existing_domain=$(env_val DOMAIN)
if [[ -n "${DOMAIN:-}" ]]; then
  :
elif [[ -n "$existing_domain" ]]; then
  read -rp "Domain [$existing_domain]: " DOMAIN || DOMAIN=""
  DOMAIN="${DOMAIN:-$existing_domain}"
else
  read -rp "Domain (e.g., chat.example.com): " DOMAIN || DOMAIN=""
fi

if [[ -z "${DOMAIN:-}" ]]; then
  error "Domain is required. Set it via the DOMAIN environment variable or enter it interactively."
  exit 1
fi

if [[ "$DOMAIN" == *://* || "$DOMAIN" == */* ]]; then
  error "DOMAIN is a hostname, not a URL: use chat.example.com, not ${DOMAIN}."
  exit 1
fi

# A public port other than 443 belongs in DOMAIN itself (chat.example.com:1443):
# it is the host clients type, and every URL the instance advertises is built
# from it. Only proxy mode can honour one. The bundled Caddy owns 80/443 and
# needs them for certificate issuance, and a tunnel always answers on 443 at
# the provider's edge.
DOMAIN_HOST="${DOMAIN%%:*}"
DOMAIN_PORT=""
if [[ "$DOMAIN" == *:* ]]; then
  DOMAIN_PORT="${DOMAIN##*:}"
  if ! [[ "$DOMAIN_PORT" =~ ^[0-9]+$ ]] || (( 10#$DOMAIN_PORT < 1 || 10#$DOMAIN_PORT > 65535 )); then
    error "DOMAIN='${DOMAIN}' is not a hostname or hostname:port."
    exit 1
  fi
  if [[ "$DEPLOY_MODE" != "proxy" ]]; then
    error "A custom public port (DOMAIN=${DOMAIN}) only works in proxy mode."
    error "All-in-One needs 80/443 for Caddy and its certificates; a tunnel serves on 443 at its edge."
    error "Re-run with DEPLOY_MODE=proxy, or drop the port from DOMAIN."
    exit 1
  fi
  info "Public port ${DOMAIN_PORT}: your reverse proxy listens there and must pass the Host header through unchanged (the snippets below do)."
fi

# DNS verification is meaningful for All-in-One (Caddy must reach this host to
# issue a certificate). In proxy/tunnel mode the DNS record points at your proxy
# or tunnel edge — often NOT this host's IP (that's the whole point) — so we only
# note what it resolves to, without warning about a mismatch.
info "Checking DNS for ${DOMAIN_HOST}..."
resolved_ip=""
if command -v dig &>/dev/null; then
  resolved_ip=$(dig +short "$DOMAIN_HOST" A 2>/dev/null | tail -1 || true)
elif command -v getent &>/dev/null; then
  resolved_ip=$(getent hosts "$DOMAIN_HOST" 2>/dev/null | awk '{print $1}' | head -1 || true)
fi

if [[ "$DEPLOY_MODE" == "allinone" ]]; then
  my_ip=$(curl -s4 --connect-timeout 5 ifconfig.me 2>/dev/null || curl -s4 --connect-timeout 5 icanhazip.com 2>/dev/null || echo "")
  if [[ -z "$resolved_ip" ]]; then
    warn "Could not resolve ${DOMAIN_HOST}. Ensure DNS is configured before Caddy can issue certificates."
  elif [[ -n "$my_ip" && "$resolved_ip" != "$my_ip" ]]; then
    warn "${DOMAIN_HOST} resolves to ${resolved_ip}, but this server appears to be ${my_ip}"
    warn "Let's Encrypt certificate issuance may fail if DNS doesn't point here."
  else
    success "${DOMAIN_HOST} resolves to ${resolved_ip:-verified}"
  fi
else
  if [[ -n "$resolved_ip" ]]; then
    info "${DOMAIN_HOST} currently resolves to ${resolved_ip} (should point at your proxy/tunnel edge)."
  else
    info "${DOMAIN_HOST} does not resolve yet — point it at your proxy/tunnel edge when ready."
  fi
fi

# ── App port (proxy / tunnel only) ──────────────────────────
# The loopback host port your proxy/tunnel forwards to. Auto-picked to avoid
# common clashes (3000/8080 are frequently taken) unless APP_PORT is set.

pick_free_port() {
  if [[ -n "${APP_PORT:-}" ]]; then
    if port_in_use_by_other "$APP_PORT"; then
      error "Requested APP_PORT=$APP_PORT is already in use by $(port_holder "$APP_PORT")."
      exit 1
    fi
    echo "$APP_PORT"; return
  fi
  local existing; existing=$(env_val APP_PORT)
  if [[ -n "$existing" ]]; then
    # Re-run: keep the existing port so the proxy/tunnel config stays valid, even
    # though our own container is currently publishing it.
    echo "$existing"; return
  fi
  local p
  for p in 8080 8081 8082 8090 8095 3001 3002 18080 28080; do
    if ! port_in_use "$p"; then echo "$p"; return; fi
  done
  for p in $(seq 8100 8200); do
    if ! port_in_use "$p"; then echo "$p"; return; fi
  done
  error "Could not find a free host port for the app. Set APP_PORT to a free port and re-run."
  exit 1
}

APP_PORT_FINAL=""
if [[ "$DEPLOY_MODE" == "proxy" || "$DEPLOY_MODE" == "tunnel" ]]; then
  APP_PORT_FINAL="$(pick_free_port)"
  success "App will be published on 127.0.0.1:${APP_PORT_FINAL}"
fi

# ── Voice, video and real-time games ────────────────────────
# Clients connect to these ports directly, whatever stands in front of the web server.
# Without an address that leads here everything else works.

MEDIA_PORT="$(setting MEDIA_PORT 50000)"
GAME_PORT="$(setting GAME_PORT 7777)"
GAME_STUN_PORT="$(setting GAME_STUN_PORT 7778)"
for port in "$MEDIA_PORT" "$GAME_PORT" "$GAME_STUN_PORT"; do
  # Of this instance itself, if this is not the first time.
  if [[ -z "$(container_state "$CONTAINER")" ]] && port_in_use "$port"; then
    error "Port $port is in use by $(port_holder "$port")."
    error "Free it, or choose others: MEDIA_PORT is for voice and video, GAME_PORT and"
    error "GAME_STUN_PORT for games. For example: GAME_PORT=7780 ./install.sh"
    exit 1
  fi
done

PUBLIC_HOST="${PUBLIC_HOST:-$(env_val MEDIA_PUBLIC_HOST)}"
if [[ -z "$PUBLIC_HOST" && "$DEPLOY_MODE" != allinone ]]; then
  echo ""
  echo "  Voice, video and real-time games do not go through your $DEPLOY_MODE. They need an"
  echo "  address that leads to this machine directly, such as 192.0.2.1 or a DNS name that no"
  echo "  proxy answers for. Everybody in a call can see it."
  read -rp "  Address [${DOMAIN_HOST}]: " PUBLIC_HOST || PUBLIC_HOST=""
fi

# ── Max upload size ─────────────────────────────────────────
# Cloudflare (free/pro) hard-caps request bodies at 100MB, so a 100MB app limit
# lets uploads fail at the edge instead of in-app. In tunnel mode we default the
# cap below that (90MB) with headroom for multipart overhead. An explicit
# MAX_UPLOAD_SIZE (env or existing .env) always wins.
if [[ "$DEPLOY_MODE" == "tunnel" ]]; then
  MAX_UPLOAD_SIZE="$(setting MAX_UPLOAD_SIZE 94371840)"   # 90 MB — under Cloudflare's 100MB body cap
else
  MAX_UPLOAD_SIZE="$(setting MAX_UPLOAD_SIZE 104857600)"  # 100 MB
fi

# ── Trusted proxy hops ──────────────────────────────────────
# The number of proxies in front of the app that may be trusted to have written
# X-Forwarded-For. Every rate limit keys on the address it produces. All three
# deployment modes are one hop, which is the app's default, so this is written
# commented-out and only becomes a live line when an operator (or a previous
# run) set one: 0 for an app exposed with nothing in front, 2 for a CDN ahead
# of an appending reverse proxy. An explicit env value or an existing .env
# value always wins; neither is second-guessed here, because only the operator
# knows their topology.
TRUSTED_PROXY_HOPS="$(setting TRUSTED_PROXY_HOPS)"

# ── Phase 3: Generate Secrets ───────────────────────────────

step "Generating configuration"

# Preserve existing secrets, generate new ones where missing
JWT_SECRET=$(env_val JWT_SECRET)
if [[ -z "$JWT_SECRET" || "$JWT_SECRET" == "change_me"* ]]; then
  JWT_SECRET=$(openssl rand -hex 32)
  info "Generated new JWT_SECRET"
else
  info "Preserved existing JWT_SECRET"
fi

# ── Phase 4: Write Configuration Files ─────────────────────

step "Writing configuration files"

# ── .env ────────────────────────────────────────────────────

# Every other setting somebody wrote into .env. This script does not know them all.
other_settings() {
  local written="$1" line name
  while IFS= read -r line || [[ -n "$line" ]]; do
    if [[ ! "$line" =~ ^[A-Z_]+= ]]; then
      continue
    fi
    name="${line%%=*}"
    # These two belong to the mode, which may have changed.
    if [[ "$name" != COMPOSE_FILE && "$name" != APP_PORT ]] && ! grep -q "^$name=" "$written"; then
      printf '%s\n' "$line"
    fi
  done < .env
}

if [[ -f .env ]]; then
  # From before the project was called Veyvox, on a machine whose containers are gone.
  if grep -qE '^(BACKSPACE|LIVEKIT)_' .env; then
    migrate_env
  fi
  cp -p .env .env.new
else
  # It holds the secret that signs everybody in.
  (umask 077 && : > .env.new)
fi

{
  cat << EOF
# Veyvox Configuration
# Generated by install.sh on $(date -u +"%Y-%m-%dT%H:%M:%SZ")

DOMAIN=${DOMAIN}

# Deployment mode: allinone | proxy | tunnel  (see ./install.sh --help / README)
DEPLOY_MODE=${DEPLOY_MODE}
EOF

  if [[ "$DEPLOY_MODE" == "proxy" || "$DEPLOY_MODE" == "tunnel" ]]; then
    cat << EOF

# Reverse-proxy / tunnel mode: layer the proxy override so the bundled Caddy is
# dropped and the app is published on 127.0.0.1:APP_PORT for your edge to reach.
# COMPOSE_FILE makes every 'docker compose' command in this directory use both
# files automatically — no -f flags needed.
COMPOSE_FILE=docker-compose.yml:docker-compose.proxy.yml
APP_PORT=${APP_PORT_FINAL}
EOF
  fi

  if [[ -n "$TRUSTED_PROXY_HOPS" ]]; then
    cat << EOF

# Proxies in front of this app that may be trusted to have written
# X-Forwarded-For. Preserved from your previous configuration or from the
# environment; see .env.example for what each value means.
TRUSTED_PROXY_HOPS=${TRUSTED_PROXY_HOPS}
EOF
  else
    cat << 'EOF'

# How many proxies sit in front of this app and may be trusted to have written
# X-Forwarded-For. It is the address every rate limit counts a request against.
# The default of 1 is right for all three deployment modes above: the bundled
# Caddy, your own reverse proxy and a tunnel daemon are each one hop. Change it
# only if your topology differs:
#   0  nothing in front at all (the app exposed directly). Leaving such an
#      instance at 1 lets a client send its own X-Forwarded-For and choose the
#      address its rate limits are counted against.
#   2  a CDN in front of your own reverse proxy, when that proxy APPENDS to
#      X-Forwarded-For. Behind the bundled Caddy the number alone does nothing
#      until Caddy's trusted_proxies names the CDN.
# Any value that is not a non-negative integer, or is above 4, stops the server
# at boot with a message instead of quietly running a number you did not pick.
# Leaving the line blank is not a value: it reads as unset and you get 1.
# TRUSTED_PROXY_HOPS=1
EOF
  fi

  cat << EOF

# Server
PORT=$(setting PORT 3000)
HOST=$(env_val HOST | grep . || echo 0.0.0.0)

# Authentication
JWT_SECRET=${JWT_SECRET}

# Registration
REGISTRATION_OPEN=$(setting REGISTRATION_OPEN true)

# Max upload size in bytes
MAX_UPLOAD_SIZE=${MAX_UPLOAD_SIZE}
EOF

  cat << EOF

# Voice, video and screen share (UDP and TCP), and real-time games (UDP, both)
MEDIA_PORT=${MEDIA_PORT}
GAME_PORT=${GAME_PORT}
GAME_STUN_PORT=${GAME_STUN_PORT}
EOF

  if [[ -n "$PUBLIC_HOST" ]]; then
    cat << EOF

# Where clients reach those two ports directly
MEDIA_PUBLIC_HOST=${PUBLIC_HOST}
GAME_PUBLIC_HOST=$(setting GAME_PUBLIC_HOST "$PUBLIC_HOST")
EOF
  fi
} > .env.new

if [[ -f .env ]]; then
  others="$(other_settings .env.new)"
  if [[ -n "$others" ]]; then
    printf '\n# Your other settings\n%s\n' "$others" >> .env.new
  fi
fi
mv .env.new .env

success ".env"

# ── Data directory ──────────────────────────────────────────

mkdir -p ./data/uploads
success "data/"

# ── Phase 6: Build & Deploy ────────────────────────────────

step "Starting Veyvox"

# Default path: pull the prebuilt multi-arch image (fast, and it spares weak/ARM
# hosts a local build that needs about 4 GB of memory). Fall back to a from-source
# build if the image can't be pulled (not published yet, private, or offline), or
# if the operator forces a build (VEYVOX_BUILD=true — e.g. running a fork).
# Records which path this install actually took, so ./update.sh knows whether to
# pull an image or rebuild, and the admin Updates panel can say which it is.
# Written *after* the decision resolves rather than alongside the rest of .env,
# so a fallback-to-build is recorded truthfully instead of as the pull that was
# attempted first.
record_install_channel() {
  local channel="$1"
  local tmp
  if [[ -f .env ]] && grep -q '^VEYVOX_INSTALL_CHANNEL=' .env; then
    # Rewritten through a temp file rather than with sed -i: GNU and BSD sed
    # disagree about -i, and this script is also read on macOS.
    tmp="$(mktemp)"
    while IFS= read -r line || [[ -n "$line" ]]; do
      if [[ "$line" == VEYVOX_INSTALL_CHANNEL=* ]]; then
        printf '%s\n' "VEYVOX_INSTALL_CHANNEL=${channel}"
      else
        printf '%s\n' "$line"
      fi
    done < .env > "$tmp"
    mv "$tmp" .env
  else
    cat >> .env << EOF

# How this instance gets its image: prebuilt | source
# Written by install.sh after the pull-or-build decision. ./update.sh reads it.
VEYVOX_INSTALL_CHANNEL=${channel}
EOF
  fi
}

if [[ "${VEYVOX_BUILD:-${BACKSPACE_BUILD:-false}}" == "true" ]]; then
  fetch_image source
  record_install_channel source
elif fetch_image prebuilt; then
  success "The image is here"
  record_install_channel prebuilt
elif "${DOCKER[@]}" image inspect "$(image_reference)" >/dev/null 2>&1; then
  warn "It could not be pulled. Using the one that is on this machine already."
  record_install_channel prebuilt
else
  warn "It could not be pulled, so it is built here. That takes long, and too much memory for"
  warn "a small machine."
  fetch_image source
  record_install_channel source
fi

# The first versions kept the data in a Docker volume.
if "${DOCKER[@]}" volume inspect backspace-data >/dev/null 2>&1 &&
   [[ ! -e data/backspace.db && ! -e data/veyvox.db ]]; then
  info "Copying the Docker volume backspace-data to ./data ..."
  "${DOCKER[@]}" run --rm --network none --entrypoint sh \
    -v backspace-data:/source:ro -v "$PWD/data:/target" "$(image_reference)" \
    -c 'cp -a /source/. /target/'
  success "Copied. The volume is still there: docker volume rm backspace-data"
fi

info "Starting services..."
if ! "${COMPOSE[@]}" up -d; then
  explain_failure "$CONTAINER"
  exit 1
fi

info "Waiting for Veyvox to become healthy..."
healthy=false
if wait_until_healthy "$CONTAINER" 120; then
  healthy=true
  success "Veyvox is healthy"
else
  warn "It is not healthy yet. See: docker compose logs $SERVICE"
fi

if ! bash scripts/ops/updater.sh install; then
  warn "Updates cannot be started from the administration, see above. ./update.sh works."
fi

# ── Phase 7: Post-deploy reachability check ──────────────
# What's verifiable differs by mode:
#   allinone      → prove https://DOMAIN works end-to-end (Caddy has a valid,
#                   publicly-trusted certificate AND the app answers over it).
#   proxy/tunnel  → prove the app answers on its loopback port (your edge then
#                   fronts it); TLS is your proxy/tunnel's job, not ours to test.

https_status="skipped"
app_reachable="unknown"

if [[ "$DEPLOY_MODE" == "allinone" ]]; then
  if [[ "$healthy" == true ]]; then
    step "Verifying HTTPS"
    https_status="pending"
    # `curl --resolve DOMAIN:443:127.0.0.1` connects to the LOCAL Caddy but
    # presents the real SNI/Host and does full certificate verification. A pass
    # proves a valid public cert is installed AND the app answers over it — and
    # it's hairpin-safe (many self-hosted boxes can't reach their own public IP).
    info "Checking for a valid TLS certificate on ${DOMAIN} (Caddy issues it on first start)..."
    for i in $(seq 1 15); do
      if curl -fsS --max-time 6 --resolve "${DOMAIN}:443:127.0.0.1" "https://${DOMAIN}/api/health" >/dev/null 2>&1; then
        https_status="live"
        break
      fi
      sleep 2
    done
    if [[ "$https_status" == "live" ]]; then
      success "HTTPS is live — a valid TLS certificate is installed and Veyvox is serving over it."
    else
      warn "HTTPS is not live yet — Caddy hasn't obtained a publicly-trusted certificate."
    fi
  fi
else
  if [[ "$healthy" == true ]]; then
    step "Verifying the app"
    app_reachable="no"
    for i in $(seq 1 10); do
      if curl -fsS --max-time 6 "http://127.0.0.1:${APP_PORT_FINAL}/api/health" >/dev/null 2>&1; then
        app_reachable="yes"
        break
      fi
      sleep 1
    done
    if [[ "$app_reachable" == "yes" ]]; then
      success "Veyvox is answering on http://127.0.0.1:${APP_PORT_FINAL} — point your $( [[ "$DEPLOY_MODE" == tunnel ]] && echo tunnel || echo 'reverse proxy') at it."
    else
      warn "Could not reach http://127.0.0.1:${APP_PORT_FINAL}/api/health yet — check: docker compose logs $SERVICE"
    fi
  fi
fi

# ── Reverse-proxy / tunnel snippet generators ──────────────
# Paste-ready configs with WebSocket upgrade, X-Forwarded-*, and a body-size cap
# already correct. Printed for proxy/tunnel modes so the operator's edge routes
# to 127.0.0.1:APP_PORT.

hr()   { echo -e "${CYAN}────────────────────────────────────────────────────────────${NC}"; }
snip() { echo -e "${BOLD}$*${NC}"; }

# Body-size cap in the proxy should match the app's MAX_UPLOAD_SIZE. Express it in
# MB for the human-facing proxy directives (round up so the proxy never rejects a
# body the app would accept).
max_mb=$(( (MAX_UPLOAD_SIZE + 1048575) / 1048576 ))

print_nginx_snippet() {
  snip "nginx  — add the map once inside http { }, then a server block:"
  hr
  cat << EOF
# --- inside http { } (once) --------------------------------
map \$http_upgrade \$connection_upgrade {
    default upgrade;
    ''      close;
}

server {
    listen ${DOMAIN_PORT:-443} ssl;
    server_name ${DOMAIN_HOST};

    # Your TLS certs (certbot, your proxy manager, etc.):
    # ssl_certificate     /etc/letsencrypt/live/${DOMAIN_HOST}/fullchain.pem;
    # ssl_certificate_key /etc/letsencrypt/live/${DOMAIN_HOST}/privkey.pem;

    client_max_body_size ${max_mb}m;   # match MAX_UPLOAD_SIZE (${MAX_UPLOAD_SIZE} bytes)
EOF
  cat << EOF

    location / {
        proxy_pass http://127.0.0.1:${APP_PORT_FINAL};
        proxy_http_version 1.1;
        # \$http_host, not \$host: \$host drops the port, and the app must see
        # the host clients actually use when the public port is not 443.
        proxy_set_header Host              \$http_host;
        proxy_set_header X-Real-IP         \$remote_addr;
        proxy_set_header X-Forwarded-For   \$proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto \$scheme;
        proxy_set_header X-Forwarded-Host  \$http_host;
        # WebSocket upgrade (chat, live events):
        proxy_set_header Upgrade    \$http_upgrade;
        proxy_set_header Connection \$connection_upgrade;
        proxy_read_timeout 3600s;
        proxy_send_timeout 3600s;
    }
}
EOF
  hr
}

print_caddy_snippet() {
  snip "Caddy  — if you run your OWN Caddy (it auto-handles WebSocket + HTTPS):"
  hr
  cat << EOF
${DOMAIN} {
    reverse_proxy 127.0.0.1:${APP_PORT_FINAL}
    request_body {
        max_size ${max_mb}MB
    }
}
EOF
  hr
}

print_traefik_snippet() {
  snip "Traefik — dynamic (file-provider) config; Traefik handles WebSocket itself:"
  hr
  cat << EOF
http:
  routers:
    veyvox:
      rule: "Host(\`${DOMAIN_HOST}\`)"
      entryPoints: [websecure]
      service: veyvox
      tls:
        certResolver: letsencrypt
  services:
    veyvox:
      loadBalancer:
        servers:
          - url: "http://127.0.0.1:${APP_PORT_FINAL}"
EOF
  hr
}

print_tunnel_snippet() {
  snip "Cloudflare Tunnel — ingress rule (cloudflared config.yml):"
  hr
  cat << EOF
tunnel: <YOUR-TUNNEL-ID>
credentials-file: /root/.cloudflared/<YOUR-TUNNEL-ID>.json

ingress:
  - hostname: ${DOMAIN}
    service: http://127.0.0.1:${APP_PORT_FINAL}
  - service: http_status:404
EOF
  hr
  echo "  Then map the hostname to the tunnel (once):"
  echo -e "    ${BOLD}cloudflared tunnel route dns <YOUR-TUNNEL-ID> ${DOMAIN}${NC}"
}

# ── Phase 8: Summary ───────────────────────────────────────

step "Veyvox is running"

echo -e "  ${BOLD}URL:${NC}       https://${DOMAIN}"
echo -e "  ${BOLD}Mode:${NC}      ${DEPLOY_MODE}"

if [[ "$DEPLOY_MODE" == "allinone" ]]; then
  case "$https_status" in
    live)    echo -e "  ${BOLD}HTTPS:${NC}     ${GREEN}Live${NC}" ;;
    pending) echo -e "  ${BOLD}HTTPS:${NC}     ${YELLOW}Not live yet${NC}" ;;
  esac
  echo ""
  if [[ "$https_status" == "pending" ]]; then
    echo -e "  ${YELLOW}The app is up, but HTTPS isn't live yet — Caddy is still trying to get a certificate.${NC}"
    echo -e "  ${YELLOW}This is normal right after install; it comes up automatically once BOTH are true:${NC}"
    echo "    1. ${DOMAIN} resolves to THIS host's public IP"
    echo "    2. Ports 80 and 443 are open and forwarded to this host from the internet"
    echo -e "  Watch progress:  ${BOLD}docker compose logs -f caddy${NC}"
    echo ""
    echo -e "  ${YELLOW}Then open https://${DOMAIN} and create the first account — it becomes the instance admin.${NC}"
  else
    echo -e "  ${YELLOW}Open https://${DOMAIN} and create the first account — it becomes the instance admin.${NC}"
  fi

  echo ""
  echo -e "  ${YELLOW}80 and 443 must be reachable from the internet before HTTPS can come up.${NC}"

elif [[ "$DEPLOY_MODE" == "proxy" ]]; then
  echo ""
  echo -e "  Veyvox listens on ${BOLD}127.0.0.1:${APP_PORT_FINAL}${NC} (loopback only — never expose it directly)."
  echo -e "  Point your reverse proxy at it, then open ${BOLD}https://${DOMAIN}${NC} and register the first account (it becomes admin)."
  echo ""
  echo -e "  ${BOLD}Paste one of these into your reverse proxy${NC} (WebSocket, X-Forwarded-*, and body cap already set):"
  echo ""
  print_nginx_snippet
  echo ""
  print_caddy_snippet
  echo ""
  print_traefik_snippet
  echo ""
  echo -e "  ${BOLD}Nginx Proxy Manager / other GUI proxies:${NC} see the field-by-field guide"
  echo -e "  in the README → 'Deployment modes' (forward to 127.0.0.1:${APP_PORT_FINAL}, enable"
  echo -e "  'Websockets Support', and set client_max_body_size ${max_mb}m in the Advanced tab)."

elif [[ "$DEPLOY_MODE" == "tunnel" ]]; then
  echo ""
  echo -e "  Veyvox listens on ${BOLD}127.0.0.1:${APP_PORT_FINAL}${NC} (loopback only). Your tunnel fronts it."
  echo -e "  Once the ingress rule is live, open ${BOLD}https://${DOMAIN}${NC} and register the first account (it becomes admin)."
  echo ""
  print_tunnel_snippet
  echo ""
  echo -e "  ${YELLOW}Upload cap:${NC} MAX_UPLOAD_SIZE is set to ${max_mb}MB to stay under Cloudflare's 100MB"
  echo -e "  request-body limit. Raising it above ~100MB will make large uploads fail at the edge."
fi

# Best-effort primary LAN IP (the address a router would port-forward to).
LAN_IP=$(ip route get 1.1.1.1 2>/dev/null | grep -oP 'src \K[0-9.]+' | head -1 || true)
echo ""
echo -e "  ${BOLD}Ports to open${NC} in the firewall of your provider, and to forward on your router"
echo "  to this machine${LAN_IP:+ (${LAN_IP})}:"
echo ""
if [[ "$DEPLOY_MODE" == "allinone" ]]; then
  echo "    80/TCP       certificates, and the way to HTTPS"
  echo "    443/TCP      everything in the browser"
fi
echo "    ${MEDIA_PORT}/UDP    voice, video and screen share"
echo "    ${MEDIA_PORT}/TCP    the same, for networks without UDP"
echo "    ${GAME_PORT}/UDP     real-time games"
echo "    ${GAME_STUN_PORT}/UDP     optional: only for games that connect players directly"
echo ""
echo "  Docker opens them on this machine by itself, past ufw and firewalld."
echo -e "  Clients reach all but 80 and 443 at ${BOLD}${PUBLIC_HOST:-$DOMAIN_HOST}${NC}. That has to lead to this"
echo "  machine directly: they do not go through a tunnel, a reverse proxy or Cloudflare. If"
echo "  it does not, set MEDIA_PUBLIC_HOST and GAME_PUBLIC_HOST in .env and run"
echo "  'docker compose up -d'. Without them everything else works."
echo ""
echo "  The name of the instance is in its administration, under the settings of the instance."

echo ""
echo -e "  ${BOLD}Commands${NC} (run from this directory):"
echo "    docker compose logs -f          # Watch logs"
echo "    docker compose restart          # Restart all services"
echo "    docker compose down             # Stop everything"
echo "    ./update.sh                                   # Update (snapshots first, rolls back if it fails)"
echo "    ./update.sh --check                           # Check for an update, changing nothing"
echo ""
