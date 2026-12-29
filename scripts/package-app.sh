#!/usr/bin/env bash
# Builds the app, the engine of its calls and the one of its pages for this computer, and makes the
# packages of them, and the one with Chromium.
#
# Usage: scripts/package-app.sh <folder for the packages>
#
# LK_CUSTOM_WEBRTC, CEF_PATH and VEYVOX_LLVM can name folders with the WebRTC, the Chromium and
# the clang that would be downloaded otherwise. On Windows it runs in Git Bash. What has to be installed is in docs/systems/clients.md.
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:?Usage: scripts/package-app.sh <folder for the packages>}
target=${CARGO_TARGET_DIR:-target}

# The packages say when this was written, not when they were made, so that the same source
# gives the same packages.
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}

package() {
  CARGO_TARGET_DIR="$target/package" cargo run --quiet --locked -p veyvox-package -- "$@"
}

webrtc=${LK_CUSTOM_WEBRTC:-$(package webrtc)}
engine_flags=()
embed_flags=()
embed_target=--bins
embed_name=veyvox-embed
suffix=
case "$(uname -s)" in
  Linux)
    formats=(deb rpm appimage)
    # WebRTC needs a newer clang than the Linux on which this is built, which is an old one
    # so that the packages run on old ones too.
    llvm=${VEYVOX_LLVM:-$(package llvm)}
    engine_flags=("CC=$llvm/bin/clang" "CXX=$llvm/bin/clang++"
      "RUSTFLAGS=-C linker=$llvm/bin/clang -C link-arg=-fuse-ld=lld")
    # The libraries that Chromium needs are not needed here.
    embed_flags=("RUSTFLAGS=-C linker=$llvm/bin/clang -C link-arg=-fuse-ld=lld \
      -C link-arg=-Wl,--allow-shlib-undefined")
    ;;
  Darwin)
    formats=(dmg)
    export MACOSX_DEPLOYMENT_TARGET=12.3
    ;;
  *)
    formats=(setup)
    suffix=.exe
    # WebRTC has the runtime of C++ in it, and two of them do not fit in one program.
    engine_flags=("RUSTFLAGS=-C target-feature=+crt-static")
    # It runs beside Chromium, where no runtime of C++ is.
    embed_flags=("${engine_flags[@]}")
    # A program of CEF starts it, so that Chromium has its sandbox.
    embed_target=--lib
    embed_name=veyvox_embed_engine.dll
    ;;
esac

chromium=${CEF_PATH:-$(package cef)}

# Three calls of cargo: in one, the features and flags of the engines would be those of the app.
env "LK_CUSTOM_WEBRTC=$webrtc" "CARGO_TARGET_DIR=$target/call" ${engine_flags[@]+"${engine_flags[@]}"} \
  cargo build --locked --release -p veyvox-call-host
env "CEF_PATH=$chromium" "CARGO_TARGET_DIR=$target/embed" ${embed_flags[@]+"${embed_flags[@]}"} \
  cargo build --locked --release -p veyvox-embed "$embed_target"
CARGO_TARGET_DIR="$target/app" cargo build --locked --release -p veyvox-desktop

for format in "${formats[@]}"; do
  package "$format" --app "$target/app/release/veyvox-desktop$suffix" \
    --engine "$target/call/release/veyvox-call$suffix" --embed "$target/embed/release/$embed_name" \
    --webrtc "$webrtc" --out "$out"
done
package chromium --out "$out"
