# syntax=docker/dockerfile:1
# Multi-stage build for the AIDC backend: one builder stage compiles the release
# binary, the runtime stage ships a small Debian image with just the binary.

FROM rust:1-slim AS build
WORKDIR /src

# A C linker is the only native toolchain the dependency tree needs (everything
# crypto/TLS is rustls; no OpenSSL).
RUN apt-get update \
    && apt-get install -y --no-install-recommends gcc libc6-dev \
    && rm -rf /var/lib/apt/lists/*

# Warm the dependency cache before copying sources so code changes don't
# rebuild the world. Cargo.lock is committed for reproducible builds.
COPY Cargo.toml rust-toolchain.toml ./
COPY Cargo.lock* ./
COPY migrations ./migrations
RUN mkdir -p src \
    && touch src/lib.rs \
    && printf 'fn main() {}\n' > src/main.rs \
    && cargo build --release --locked

# Keep warmed dependency artifacts, but discard dummy package targets.
RUN rm -rf src

COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home /nonexistent --shell /usr/sbin/nologin aidc

COPY --from=build /src/target/release/aidc-backend /usr/local/bin/aidc-backend

USER aidc
EXPOSE 8080

# The app listens on AIDC_BIND_ADDR, else 0.0.0.0:$PORT (Reverhost assigns
# PORT), else 0.0.0.0:8080. Liveness only; readiness (database) is /readyz.
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:\${PORT:-8080}/healthz" || exit 1

ENTRYPOINT ["aidc-backend"]
