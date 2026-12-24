# syntax=docker/dockerfile:1
# Built from the repository root: docker compose build
FROM rust:1.100.1-bookworm@sha256:ee8a3230f0354f37138a93947f3e75893448215e160623e125340aa2da114b1d AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
# The caches are shared by all Arivien images, so the libraries compile once.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,id=arivien-target,target=/src/target,sharing=locked \
    cargo build --release --locked -p frigate-normalizer && cp target/release/arivien-normalizer /arivien-normalizer

FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c
# procps: pgrep for the healthcheck. sqlite3: audit queries and backups.
RUN apt-get update \
 && apt-get install -y --no-install-recommends procps sqlite3 \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 10001 --no-create-home --shell /usr/sbin/nologin arivien \
 && install -d -o arivien -g arivien -m 0750 /data /raw /backup /index /settings /semantics /frigate /phone /home-assistant
COPY --from=build /arivien-normalizer /usr/local/bin/arivien-normalizer
USER arivien
ARG VERSION=0.6.0
ARG COMMIT=unknown
LABEL org.opencontainers.image.title="arivien-normalizer" org.opencontainers.image.version="$VERSION" org.opencontainers.image.revision="$COMMIT"
# The process runs, and it heard from the broker within the last minute.
# The ^ keeps pgrep from finding this healthcheck itself.
HEALTHCHECK --interval=10s --timeout=5s --start-period=20s --retries=3 \
  CMD pgrep -f '^/usr/local/bin/arivien-normalizer' >/dev/null && test -n "$(find /tmp/alive -mmin -1 2>/dev/null)"
CMD ["/usr/local/bin/arivien-normalizer"]
