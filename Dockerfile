# syntax=docker/dockerfile:1

# ---------- Builder ----------
# sqlx 0.9 requires Rust >= 1.94, so the builder tracks a recent stable.
FROM rust:1.99-slim AS builder

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        pkg-config libssl-dev libsqlite3-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Cache dependencies separately from the sources.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs \
    && cargo build --release \
    && rm -rf src

COPY src ./src
# rust-i18n embeds the translation files at compile time.
COPY locales ./locales

# Build for real. Touching main.rs forces a rebuild of the crate.
RUN touch src/main.rs && cargo build --release

# ---------- Runtime ----------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates libssl3 libsqlite3-0 procps \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd -r miyritsu \
    && useradd -r -g miyritsu -m -d /app miyritsu

WORKDIR /app

COPY --from=builder /app/target/release/miyritsu /usr/local/bin/miyritsu
COPY permissions.json ./permissions.json

# SQLite lives on a volume so data survives container replacement.
RUN mkdir -p /app/data && chown -R miyritsu:miyritsu /app

USER miyritsu

ENV DATABASE_URL="sqlite:///app/data/miyritsu.db" \
    PERMISSIONS_FILE="/app/permissions.json" \
    RUST_LOG="info"

VOLUME ["/app/data"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD pgrep -x miyritsu > /dev/null || exit 1

ENTRYPOINT ["miyritsu"]
