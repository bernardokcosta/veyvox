#!/usr/bin/env bash
# Builds the app, the engine of its calls and the one of its pages for this computer, and makes the
# packages of them, and the one with Chromium.
#
# Usage: scripts/package-app.sh <folder for the packages>
#
# What it can be told, and what has to be installed, is in engines.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:?Usage: scripts/package-app.sh <folder for the packages>}
# shellcheck source=scripts/engines.sh
source scripts/engines.sh

# The packages say when this was written, not when they were made, so that the same source
# gives the same packages.
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}

# Three calls of cargo: in one, the features and flags of the engines would be those of the app.
call_cargo build --locked --release -p veyvox-call-host
embed_cargo build --locked --release -p veyvox-embed "$embed_target"
CARGO_TARGET_DIR="$target/app" cargo build --locked --release -p veyvox-desktop

for format in "${formats[@]}"; do
  package "$format" --app "$target/app/release/veyvox-desktop$suffix" \
    --engine "$target/call/release/veyvox-call$suffix" --embed "$target/embed/release/$embed_name" \
    --webrtc "$webrtc" --out "$out"
done
package chromium --out "$out"
