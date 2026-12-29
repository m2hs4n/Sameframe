# syntax=docker/dockerfile:1
#
# Sameframe — single image: Rust server + SvelteKit SPA + ffmpeg + yt-dlp (+ deno).
#
#   docker build -t sameframe .
#   docker build -t sameframe --build-arg YTDLP_VERSION=2026.12.12 .   # pin yt-dlp
#   docker build -t sameframe --build-arg BUILD_JOBS=8 .         # faster on big machines
#
# Multi-arch: `docker buildx build --platform linux/amd64,linux/arm64 .` — nothing below
# downloads an architecture-specific file without going through a multi-arch base image.

ARG NODE_VERSION=26
ARG RUST_VERSION=1.100
ARG DEBIAN_RELEASE=trixie
ARG DENO_VERSION=2.9.9

# ---------------------------------------------------------------------------------------
# 1. Web app (static SPA, precompressed .br/.gz)
# ---------------------------------------------------------------------------------------
FROM --platform=$BUILDPLATFORM node:${NODE_VERSION}-${DEBIAN_RELEASE}-slim AS web
WORKDIR /src/web
ENV CI=true \
    NODE_OPTIONS=--max-old-space-size=2048
COPY web/package.json web/package-lock.json web/.npmrc ./
RUN --mount=type=cache,target=/root/.npm,sharing=locked \
    npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build

# ---------------------------------------------------------------------------------------
# 2. Server (release build; dependencies cached in their own layer)
# ---------------------------------------------------------------------------------------
FROM rust:${RUST_VERSION}-slim-${DEBIAN_RELEASE} AS server
WORKDIR /src/server
# Parallel rustc jobs. 2 keeps peak memory around 2-3 GB (the release profile uses LTO);
# raise it on machines with plenty of RAM (`--build-arg BUILD_JOBS=8`), empty = all CPUs.
ARG BUILD_JOBS=2
ENV CARGO_TERM_COLOR=never \
    CARGO_INCREMENTAL=0

# Build only the dependencies against stub sources, so editing server code does not
# rebuild ~300 crates. The target dir stays in the layer (not a cache mount) so CI layer
# caches benefit too; the crate registry is a cache mount.
COPY server/Cargo.toml server/Cargo.lock ./
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    mkdir -p src && echo 'fn main() {}' > src/main.rs && : > src/lib.rs \
 && cargo build --release --locked ${BUILD_JOBS:+--jobs $BUILD_JOBS} \
 && rm -rf src

COPY server/ ./
# COPY keeps the context's mtimes, which can be older than the stub build: touch so cargo
# notices the real sources.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    touch src/main.rs src/lib.rs \
 && cargo build --release --locked ${BUILD_JOBS:+--jobs $BUILD_JOBS} \
 && install -Dm755 target/release/sameframe-server /out/sameframe-server

# ---------------------------------------------------------------------------------------
# 3. deno (yt-dlp's JavaScript runtime for YouTube) — official multi-arch binary image
# ---------------------------------------------------------------------------------------
FROM denoland/deno:bin-${DENO_VERSION} AS deno

# ---------------------------------------------------------------------------------------
# 4. Runtime
# ---------------------------------------------------------------------------------------
# Debian 13 "trixie" ships ffmpeg 7.1 (libx264, libwebp, native AAC) from the archive, so
# the image needs no third-party ffmpeg build and stays multi-arch for free.
FROM debian:${DEBIAN_RELEASE}-slim AS runtime

ARG UID=1000
ARG GID=1000
# yt-dlp release tag (e.g. 2026.12.12) or "latest" at build time.
ARG YTDLP_VERSION=latest

# yt-dlp is installed as the official *zipapp* run by Debian's python3, not the PyInstaller
# standalone binary: the zipapp is one architecture-independent file (no per-arch URLs),
# starts faster (the onefile binary unpacks itself to /tmp on every run, and yt-dlp is run
# for every probe), bundles the EJS scripts YouTube needs, and can be replaced in place by
# SAMEFRAME_YTDLP_AUTO_UPDATE. python3 also gives us a curl-free HEALTHCHECK.
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates ffmpeg python3 tini \
 # Debian's ffmpeg drags in Mesa's GPU drivers (LLVM, Z3, gallium: ~190 MB). Nothing links
 # them directly — libglvnd only dlopen()s them for OpenGL, which a headless server never
 # uses — so drop them, then prove every ffmpeg/ffprobe library still resolves.
 && dpkg-query -W -f '${binary:Package}\n' \
      'libgl1-mesa-dri' 'libglx-mesa0' 'libegl-mesa0' 'mesa-libgallium' 'mesa-vulkan-drivers' \
      'libllvm*' 'libz3-*' 2>/dev/null \
    | xargs -r dpkg --purge --force-depends \
 && ! ldd /usr/bin/ffmpeg /usr/bin/ffprobe | grep 'not found' \
 && ffmpeg -hide_banner -loglevel error -f lavfi -i testsrc=d=0.2 -c:v libx264 -f null - \
 && rm -rf /var/lib/apt/lists/* /var/cache/apt/* \
      /usr/share/doc/* /usr/share/man/* /usr/share/info/* \
 && groupadd --gid "$GID" sameframe \
 && useradd --uid "$UID" --gid "$GID" --home-dir /data --no-create-home \
      --shell /usr/sbin/nologin sameframe \
 && mkdir -p /data /app \
 && chown "$UID:$GID" /data

COPY --chmod=755 docker/entrypoint.sh /usr/local/bin/sameframe-entrypoint
# 755, not 644: --chmod also applies to the directory COPY creates.
COPY --chmod=755 docker/fetch-ytdlp.py docker/healthcheck.py /usr/local/lib/sameframe/

RUN python3 /usr/local/lib/sameframe/fetch-ytdlp.py \
      --version "$YTDLP_VERSION" --dest /usr/local/bin/yt-dlp \
 && yt-dlp --version

COPY --from=deno /deno /usr/local/bin/deno
COPY --from=server /out/sameframe-server /usr/local/bin/sameframe-server
COPY --from=web /src/web/build /app/public

ENV SAMEFRAME_DATA_DIR=/data \
    SAMEFRAME_STATIC_DIR=/app/public \
    SAMEFRAME_BIND=0.0.0.0:8080 \
    XDG_CONFIG_HOME=/data/config \
    XDG_CACHE_HOME=/data/cache \
    DENO_DIR=/data/cache/deno \
    DENO_NO_UPDATE_CHECK=1 \
    PYTHONDONTWRITEBYTECODE=1

ARG VERSION=dev
ARG REVISION=
LABEL org.opencontainers.image.title="Sameframe Production" \
      org.opencontainers.image.description="Self-hosted, account-based watch-together server" \
      org.opencontainers.image.licenses="MIT" \
      org.opencontainers.image.version="$VERSION" \
      org.opencontainers.image.revision="$REVISION"

USER sameframe
WORKDIR /app
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
  CMD ["python3", "/usr/local/lib/sameframe/healthcheck.py"]
STOPSIGNAL SIGTERM
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/sameframe-entrypoint"]
CMD ["sameframe-server"]
