# Stage 1: Build React + TradingView K-line PWA via Bun + Vite 8
FROM oven/bun:1-alpine AS web-builder
WORKDIR /src/apps/mobile
COPY apps/mobile/package.json apps/mobile/bun.loc[k] ./
RUN bun install --frozen-lockfile || bun install
COPY apps/mobile/ ./
RUN bun run build

# Stage 2: Build Rust single binary (radar-server + radar CLI)
FROM rust:1.91-slim-bookworm AS rust-builder
RUN apt-get update && apt-get install -y --no-install-recommends build-essential cmake perl && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.loc[k] ./
COPY crates/ ./crates/
RUN cargo build --release -p radar-server -p radar-cli

# Stage 3: Minimal runtime image (~35MB RAM footprint)
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tzdata && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=rust-builder /src/target/release/radar-server /usr/local/bin/radar-server
COPY --from=rust-builder /src/target/release/radar /usr/local/bin/radar
COPY --from=web-builder /src/apps/mobile/dist /app/web

ENV RADAR_SERVER_HOST=0.0.0.0 \
    RADAR_SERVER_PORT=8080 \
    RADAR_DB_PATH=/app/data/radar.db \
    RADAR_WEB_DIST_DIR=/app/web

VOLUME ["/app/data"]
EXPOSE 8080
CMD ["radar-server"]
