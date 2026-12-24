# syntax=docker/dockerfile:1
# The Beam server image (backlog 73; docs/operations/server.md): the web app, the server with
# SQLite compiled in, nothing else. Runtime: distroless (no shell), non-root (UID 65532), every
# write goes to the /data volume, so the root filesystem can be read-only. Backups go to /backups,
# if BEAM_BACKUP_DIR says so and a volume is mounted there (docker-compose.yml does both).
#
#   docker build -t beam-server .
#   docker run -d -p 127.0.0.1:8080:8080 -v beam-data:/data --read-only --tmpfs /tmp \
#     -e BEAM_ADMIN_USER=admin -e BEAM_ADMIN_PASSWORD_FILE=/run/secrets/admin beam-server
#
# The base images are arguments so a build can pin them (story 81 pins digests).
ARG NODE_IMAGE=node:24-trixie
ARG RUST_IMAGE=rust:1-trixie
ARG RUNTIME_IMAGE=gcr.io/distroless/cc-debian13:nonroot

# ── 1. The web app: the core compiled to WASM, then TypeScript and Vite ──────────────────────
FROM ${NODE_IMAGE} AS web
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
      | sh -s -- -y --no-modify-path --profile minimal --default-toolchain stable --target wasm32-unknown-unknown
WORKDIR /src
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY crates crates
COPY web/package.json web/package-lock.json web/
RUN cd web && npm ci
COPY tests/fixtures/basic.archimate tests/fixtures/basic.archimate
COPY web web
RUN cd web && npm run build

# ── 2. The server, with SQLite compiled in (needs the C compiler of this image) ──────────────
FROM ${RUST_IMAGE} AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY crates crates
RUN cargo build --release --locked -p beam-server --features sqlite \
 && mkdir -p /data && mkdir -m 700 /backups

# ── 3. Runtime ─────────────────────────────────────────────────────────────────────────────
FROM ${RUNTIME_IMAGE}
COPY --from=server /src/target/release/beam-server /app/beam-server
COPY --from=web /src/web/dist /app/web
COPY --from=server --chown=65532:65532 /data /data
# A new volume mounted here takes over this owner and mode.
COPY --from=server --chown=65532:65532 /backups /backups
ENV BEAM_LISTEN=0.0.0.0:8080 \
    BEAM_DATA_DIR=/data \
    BEAM_WEB_DIR=/app/web \
    BEAM_STORE=sqlite \
    BEAM_LOG_FORMAT=json
USER 65532:65532
EXPOSE 8080
VOLUME ["/data"]
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 CMD ["/app/beam-server", "healthcheck"]
ENTRYPOINT ["/app/beam-server"]
