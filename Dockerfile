# ============================================================
# Veyvox: one image with the server, its helper programs and the web client
# ============================================================
#   web        builds the web client
#   manifests  what the dependencies of the server are compiled from
#   server     compiles them, then our own code
#   runtime    what ships: no compiler, no Node, nothing that installs anything
#
# Every base is pinned by the digest of its multi-arch index, so the same line works
# on amd64 and arm64. To renew one, see docs/systems/deployment.md, "Image".

# ── Web client ──────────────────────────────────────────────
FROM node:24-slim@sha256:57701ab7c5e907b8a28c043c4ae5dad66156fc2016bc05602f07d688cf2c0202 AS web

RUN corepack enable && corepack prepare pnpm@10.34.10 --activate
WORKDIR /src

COPY package.json pnpm-workspace.yaml pnpm-lock.yaml tsconfig.base.json ./
COPY patches/ patches/
COPY packages/shared/package.json packages/shared/
COPY packages/web/package.json packages/web/
RUN pnpm install --frozen-lockfile --filter @veyvox/web...

COPY packages/shared/ packages/shared/
COPY packages/web/ packages/web/
# The build starts with the check of the translations.
COPY scripts/check-i18n.mjs scripts/i18n-allowlist.json scripts/i18n-pending.txt scripts/
COPY scripts/i18n/ scripts/i18n/
RUN pnpm --filter @veyvox/web build

# ── Rust workspace without our code ─────────────────────────
# Changes only when a dependency does, so a change in our code compiles neither them
# nor the C++ of mediasoup again.
FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS manifests

WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
RUN find crates -type f ! -name Cargo.toml -delete && \
    find crates -type d -empty -delete && \
    for crate in crates/*; do \
      mkdir "$crate/src" && \
      touch "$crate/src/lib.rs" && \
      echo 'fn main() {}' > "$crate/src/main.rs" || exit 1; \
    done && \
    mkdir crates/protocol/src/bin crates/server/examples && \
    echo 'fn main() {}' > crates/protocol/src/bin/protocol-types.rs && \
    echo 'fn main() {}' > crates/server/examples/benchmark.rs

# ── Server ──────────────────────────────────────────────────
FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS server

# For the C++ of mediasoup, which builds with Python tools it downloads itself.
RUN apt-get update && \
    apt-get install -y --no-install-recommends g++ make python3 python3-pip python3-venv && \
    rm -rf /var/lib/apt/lists/* && \
    rustup target add wasm32-wasip1
WORKDIR /src

COPY --from=manifests /src/ ./
RUN cargo build --release --locked -p veyvox -p veyvox-media -p veyvox-play && \
    cargo build --profile game-engine --locked -p veyvox-game-js --target wasm32-wasip1 && \
    rm -r crates

COPY crates/ crates/
# Cargo goes by the time of a file, and these may be older than the empty ones were.
RUN find crates -name '*.rs' -exec touch {} + && \
    cargo build --release --locked -p veyvox -p veyvox-media -p veyvox-play && \
    cargo build --profile game-engine --locked -p veyvox-game-js --target wasm32-wasip1 && \
    install -D -t /out target/release/veyvox target/release/veyvox-media target/release/veyvox-play && \
    install -m 644 -t /out target/wasm32-wasip1/game-engine/veyvox-game-js.wasm

# ── What ships ──────────────────────────────────────────────
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS runtime

# ffmpeg makes the pictures of videos and measures sounds. The data directory of every instance belongs to uid 1000.
RUN apt-get update && \
    apt-get upgrade -y --no-install-recommends && \
    apt-get install -y --no-install-recommends ca-certificates ffmpeg && \
    rm -rf /var/lib/apt/lists/* && \
    useradd --uid 1000 --no-create-home --home-dir /app/data --shell /usr/sbin/nologin veyvox

WORKDIR /app
COPY docker-entrypoint.sh /usr/local/bin/
RUN chmod 755 /usr/local/bin/docker-entrypoint.sh && mkdir -p data/uploads
COPY LICENSE NOTICE ./
COPY --from=web /src/packages/web/dist/ web/
# The server looks for its helper programs, and for the engine that runs the JavaScript of
# games, beside itself.
COPY --from=server /out/ ./

ENV PATH="/app:${PATH}" \
    HOME=/app/data \
    HOST=0.0.0.0 \
    PORT=3000 \
    DB_PATH=/app/data/veyvox.db \
    UPLOAD_DIR=/app/data/uploads \
    VEYVOX_WEB_DIR=/app/web \
    SQLITE_TMPDIR=/app/data

# AGPL-3.0 § 13: the instance says which source it was built from.
ARG VEYVOX_COMMIT=""
ENV VEYVOX_COMMIT=$VEYVOX_COMMIT

EXPOSE 3000 50000/tcp 50000/udp 7777/udp 7778/udp

# The first start after an update from 1.x converts the database, which takes a while.
HEALTHCHECK --interval=15s --timeout=5s --start-period=10m --retries=5 \
  CMD ["veyvox", "health"]

ENTRYPOINT ["docker-entrypoint.sh"]
CMD ["veyvox"]
