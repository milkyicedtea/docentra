# syntax=docker/dockerfile:1

# The API serves the built SPA, so one image contains both.
FROM oven/bun:1-slim AS web
WORKDIR /web
ENV BUN_INSTALL_CACHE_DIR=/bun-cache
COPY web/package.json web/bun.lock ./
RUN --mount=type=cache,target=/bun-cache bun install --frozen-lockfile
COPY web/ ./
RUN bun run build

FROM rust:1.100-slim-trixie AS api
RUN apt-get update && \
  apt-get install -y --no-install-recommends pkg-config && \
  rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY api/Cargo.toml api/Cargo.lock ./
COPY api/migrations ./migrations
COPY api/src ./src
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
  --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
  --mount=type=cache,target=/app/target,sharing=locked \
  cargo build --release --bin docentra-api --bin docentra-admin && \
  cp target/release/docentra-api target/release/docentra-admin /app/

FROM debian:13-slim
RUN apt-get update && \
  apt-get install -y --no-install-recommends ca-certificates curl && \
  rm -rf /var/lib/apt/lists/* && \
  useradd --create-home --uid 10001 docentra
WORKDIR /app

COPY --from=api /app/docentra-api /usr/local/bin/docentra-api
COPY --from=api /app/docentra-admin /usr/local/bin/docentra-admin
COPY --from=web /web/build /app/static

ENV ROCKET_ADDRESS=0.0.0.0 \
  ROCKET_PORT=8000 \
  STATIC_DIR=/app/static

EXPOSE 8000
USER docentra
HEALTHCHECK --interval=30s --timeout=3s --start-period=15s \
  CMD curl -fsS http://127.0.0.1:8000/api/v1/health || exit 1
ENTRYPOINT ["docentra-api"]
