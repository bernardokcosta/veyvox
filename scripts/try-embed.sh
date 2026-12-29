#!/usr/bin/env bash
# Runs the tests of the engine for pages with what scripts/package-app.sh made: the program of
# the app, and the Chromium that an installed app loads.
#
# Usage: scripts/try-embed.sh <folder with the packages>
#
# For Windows and macOS. On Linux Chromium needs a user who may make a sandbox.
set -euo pipefail
cd "$(dirname "$0")/.."

packages=$(cd "${1:?Usage: scripts/try-embed.sh <folder with the packages>}" && pwd)
target=${CARGO_TARGET_DIR:-target}/embed
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
tar -xJf "$packages"/Veyvox-*.engine.tar.xz -C "$folder"

case "$(uname -s)" in
  Darwin)
    export VEYVOX_EMBED_ENGINE=$folder VEYVOX_EMBED_PROGRAM=$PWD/$target/release/veyvox-embed
    ;;
  *)
    cp "$folder/bootstrap.exe" "$folder/veyvox-embed.exe"
    cp "$target/release/veyvox_embed_engine.dll" "$folder/veyvox-embed.dll"
    VEYVOX_EMBED_PROGRAM=$(cygpath -m "$folder/veyvox-embed.exe")
    export VEYVOX_EMBED_PROGRAM
    ;;
esac

CEF_PATH=${CEF_PATH:-$(CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}/package" \
  cargo run --quiet --locked -p veyvox-package -- cef)}
export CEF_PATH
CARGO_TARGET_DIR=$target cargo test --locked --release -p veyvox-embed --test engine -- --ignored --test-threads 1
