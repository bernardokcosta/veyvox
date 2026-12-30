#!/usr/bin/env bash
# Checks and tests what only the apps for computers have: windows, sound, video, and the engines
# of calls and of pages. The rest of the repository is `cargo test`.
#
# Usage: scripts/check-apps.sh
#
# What it can be told, and what has to be installed, is in engines.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/engines.sh
source scripts/engines.sh

apps=(-p veyvox-desktop -p veyvox-native -p veyvox-platform -p veyvox-audio -p veyvox-video
  -p veyvox-old-app -p veyvox-update -p veyvox-activity)
engine=(-p veyvox-rtc -p veyvox-call-host)
# Copies of other people's code with our changes, see vendor/README.md.
changed=(-p blitz-dom -p blitz-paint -p blitz-shell)

export CARGO_TARGET_DIR="$target/app"
cargo clippy --locked "${apps[@]}" --all-targets -- -D warnings
cargo test --locked "${apps[@]}"
cargo test --locked "${changed[@]}" --lib
export CARGO_TARGET_DIR="$target"
call_cargo clippy --locked "${engine[@]}" --all-targets -- -D warnings
call_cargo test --locked "${engine[@]}"
embed_cargo clippy --locked -p veyvox-embed --all-targets -- -D warnings
