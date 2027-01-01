#!/usr/bin/env bash
# Runs an image of Veyvox the way an instance does, with the real Docker: a new instance,
# then one of 1.18.7 that ./update.sh brings over. CI calls it, and it needs port 18080.
#
# Usage: scripts/check-image.sh <image:tag>      the image has to be on this machine
#
# It works in a directory of its own and removes what it started. Do not run it on a
# machine that has an instance: the containers have the same names.
set -euo pipefail

IMAGE="$1"
ORIGIN="http://127.0.0.1:18080"
OLD_VERSION="v1.18.7"
OLD_IMAGE="veyvox-1.x"
ACCOUNT='{"username":"alice","password":"only-for-this-check","acceptedTerms":{"veyvox":1}}'

repository="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"

if [[ -n "$(docker container ls --all --quiet --filter name='^(veyvox|backspace)$')" ]]; then
  echo "There is an instance on this machine already." >&2
  exit 1
fi

clean_up() {
  local result=$?
  if (( result != 0 )); then
    docker logs veyvox 2>&1 | tail -50 || true
    sudo -n journalctl --no-pager -u veyvox-updater 2>/dev/null | tail -50 || true
  fi
  if [[ -f "$work/old/scripts/ops/updater.sh" ]]; then
    bash "$work/old/scripts/ops/updater.sh" remove || true
  fi
  docker rm -f veyvox backspace >/dev/null 2>&1 || true
  # Its files belong to the user of the container.
  docker run --rm --user 0:0 --entrypoint sh -v "$work:/work" "$IMAGE" -c 'rm -rf /work/*' || true
  docker network rm new_internal old_internal >/dev/null 2>&1 || true
  rmdir "$work" || true
}
trap clean_up EXIT

# What install.sh would write for a proxy, and that the image is here already.
prepare() {
  local directory="$1" prefix="$2" name="$3" tag="$4"
  cat > "$directory/.env" << EOF
DOMAIN=instance.example
DEPLOY_MODE=proxy
COMPOSE_FILE=docker-compose.yml:docker-compose.proxy.yml:local.yml
APP_PORT=18080
JWT_SECRET=$(openssl rand -hex 32)
${prefix}_IMAGE=$name
${prefix}_IMAGE_TAG=$tag
EOF
  mkdir -p "$directory/data"
}

use_local_image() {
  printf 'services:\n  veyvox:\n    pull_policy: never\n' > "$1/local.yml"
}

post() {
  curl --fail --silent --show-error --max-time 10 --header 'Content-Type: application/json' \
    --data "$ACCOUNT" "$ORIGIN/api/auth/$1"
}

# grep reads to the end below, without --quiet: ending early ends the command before it
# too, and pipefail takes that for a failure.
echo "== A new instance"
mkdir "$work/new"
git -C "$repository" archive HEAD | tar x -C "$work/new"
prepare "$work/new" VEYVOX "${IMAGE%:*}" "${IMAGE##*:}"
use_local_image "$work/new"
cd "$work/new"
docker compose up --detach --no-deps --wait --wait-timeout 120 veyvox

curl --fail --silent --max-time 10 "$ORIGIN/" | grep '<title>Veyvox</title>' > /dev/null
post register > /dev/null
./backup.sh
test "$(docker exec veyvox stat -c %u /proc/1)" = 1000
for program in veyvox-media veyvox-play; do
  # A process may end while they are read, like the health check.
  docker exec veyvox sh -c "cat /proc/[0-9]*/comm || true" | grep "^$program\$" > /dev/null
done
docker exec veyvox ffmpeg -version > /dev/null
docker exec veyvox test -s /app/veyvox-game-js.wasm
docker compose down

echo "== From $OLD_VERSION"
mkdir "$work/old"
git -C "$repository" archive "$OLD_VERSION" | tar x -C "$work/old"
# From its source: no registry has the images of 1.x any more.
docker buildx build --quiet --load --tag "$OLD_IMAGE:${OLD_VERSION#v}" "$work/old"
prepare "$work/old" BACKSPACE "$OLD_IMAGE" "${OLD_VERSION#v}"
printf 'services: {}\n' > "$work/old/local.yml"
cd "$work/old"
docker compose up --detach --no-deps --wait --wait-timeout 120 backspace
post register > /dev/null

# What `git pull` brings. The tag would keep the instance on the old version.
git -C "$repository" archive HEAD | tar x -C "$work/old"
sed -i "s|^BACKSPACE_IMAGE=.*|VEYVOX_IMAGE=${IMAGE%:*}|; s|^BACKSPACE_IMAGE_TAG=.*|VEYVOX_IMAGE_TAG=${IMAGE##*:}|" .env
use_local_image "$work/old"
./update.sh --yes

post login > /dev/null
test -z "$(docker container ls --all --quiet --filter name='^backspace$')"
docker inspect --format '{{json .NetworkSettings.Networks}}' veyvox | grep '"backspace"' > /dev/null

# With the real systemd. There is nothing newer than this image, so it has to say so.
if [[ -d /run/systemd/system ]]; then
  echo "== An update that the server asks for"
  docker exec veyvox grep '"ready"' /app/updater/status.json > /dev/null
  if docker exec veyvox sh -c 'echo > /app/updater/status.json' 2> /dev/null; then
    echo "The server can write what only the updater should." >&2
    exit 1
  fi
  docker exec veyvox touch /app/data/update-request
  for _ in {1..60}; do
    if docker exec veyvox grep '"failed","reason":"pinned"' /app/updater/status.json > /dev/null; then
      break
    fi
    sleep 2
  done
  docker exec veyvox grep '"failed","reason":"pinned"' /app/updater/status.json > /dev/null
  docker exec veyvox test ! -e /app/data/update-request
fi
docker compose down
echo "== All of it works"
