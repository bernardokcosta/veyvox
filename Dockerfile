# ============================================================
# Veyvox: one image with the server, its helper programs and the page for browsers
# ============================================================
#   manifests  what the dependencies of our code are compiled from
#   page       compiles those of the page, then the page
#   server     compiles those of the server, then the server
#   runtime    what ships: no compiler, no Node, nothing that installs anything
#
# Every base is pinned by the digest of its multi-arch index, so the same line works
# on amd64 and arm64. To renew one, see docs/systems/deployment.md, "Image".

# ── Rust workspace without our code ─────────────────────────
# Changes only when a dependency does, so a change in our code compiles neither them
# nor the C++ of mediasoup again.
FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS manifests

WORKDIR /src
COPY Cargo.toml Cargo.lock ./
# Other people's code that we changed. It is compiled like every dependency.
COPY vendor/ vendor/
COPY crates/ crates/
RUN find crates -type f ! -name Cargo.toml -delete && \
    find crates -type d -empty -delete && \
    for crate in crates/*; do \
      mkdir "$crate/src" && \
      touch "$crate/src/lib.rs" && \
      echo 'fn main() {}' > "$crate/src/main.rs" || exit 1; \
    done && \
    mkdir crates/server/examples && \
    echo 'fn main() {}' > crates/server/examples/benchmark.rs

# ── Page ────────────────────────────────────────────────────
FROM rust:1.100.1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e AS page

RUN rustup target add wasm32-unknown-unknown
WORKDIR /src

COPY --from=manifests /src/ ./
RUN cargo build --locked -p veyvox-page -p veyvox-package && \
    cargo build --profile page --locked -p veyvox-web --target wasm32-unknown-unknown && \
    cargo build --profile game-engine --locked -p veyvox-worklet --target wasm32-unknown-unknown && \
    rm -r crates

COPY crates/ crates/
# Cargo goes by the time of a file, and these may be older than the empty ones were.
RUN find crates -name '*.rs' -exec touch {} + && \
    cargo run --locked -p veyvox-page -- /out && \
    cargo run --locked -p veyvox-package -- licences --of page --out /out/licences.txt && \
    cargo run --locked -p veyvox-package -- licences --of server --out /licences.txt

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
COPY --from=page /out/ web/
# What the authors of the crates in the server ask to pass on. Those of the page are with it.
COPY --from=page /licences.txt LICENSE.crates.txt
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
