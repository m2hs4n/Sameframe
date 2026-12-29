# Development

## Prerequisites

| Tool | Version | Used for |
|---|---|---|
| Rust (rustup recommended) | ≥ 1.88, with `rustfmt` and `clippy` | `server/` |
| Node.js + npm | 22.12 or newer (current LTS recommended) | `web/` |
| ffmpeg + ffprobe | any recent, with libx264 / libwebp | library processing; media tests are skipped without it |
| yt-dlp (+ deno) | recent | server-side downloads only (optional for most work) |
| GNU make | — | shortcuts (optional) |
| Docker | with BuildKit / Compose v2 | image builds (optional) |

## Running it

```sh
make dev
```

This starts both halves and stops both on Ctrl-C:

- the server (`cargo run`, debug build) on `127.0.0.1:8080` with its data in `./data`;
- the Vite dev server on <http://localhost:5173>, which serves the SPA with hot reload and
  proxies `/api` — including the room WebSocket upgrades — to the server.

Open <http://localhost:5173>. On the first run the admin account is `admin` /
`sameframe-dev` (`DEV_ADMIN_PASSWORD`; it only applies while no admin exists). Delete
`./data` to start from scratch.

Separately, in two terminals: `make server` and `make web`. Without make:

```sh
cd server && SAMEFRAME_DATA_DIR=../data SAMEFRAME_ADMIN_PASSWORD=sameframe-dev cargo run
cd web && npm ci && npm run dev
```

The Vite proxy target is `SAMEFRAME_API` (default `http://127.0.0.1:8080`). It is
configured with `changeOrigin: false` on purpose: the server's origin check compares
`Origin` with `Host`, so a proxy that rewrites one of them breaks every POST.

To try the production setup locally: `make build`, then run
`server/target/release/sameframe-server` with `SAMEFRAME_STATIC_DIR=web/build` and open
<http://localhost:8080>.

## Make targets

```
make help        list targets
make dev         server + web dev server
make server      server only            make web        web dev server only
make test        cargo test + vitest     make lint       fmt/clippy/prettier/eslint/svelte-check
make fmt         format everything       make build      release build of both
make docker      build the image         make up / down  docker compose up -d / down
```

## Tests and checks

```sh
make test         # cd server && cargo test   +   cd web && npm test
make lint         # cargo fmt --check, cargo clippy --all-targets -D warnings,
                  # npm run lint (prettier + eslint), npm run check (svelte-check)
```

- **Server unit tests** live next to the code (`#[cfg(test)]`). The room state machine
  (`server/src/room/state.rs`, tests in `room/state/tests.rs`) is pure — time is passed
  in — so synchronisation rules are tested without sockets or sleeps.
- **Server integration tests** (`server/tests/`) start a real server in-process on an
  ephemeral port with a temporary data directory (`tests/common/mod.rs`) and talk HTTP and
  WebSocket to it. Media tests generate small files with ffmpeg and are skipped when
  `ffmpeg` is not on the `PATH`.
- **Web unit tests** (vitest, `*.spec.ts` next to the code): clock offset selection, the
  sync decision function, YouTube intent reconciliation, connection/reconnect policy,
  chat grouping, upload chunk planning and retry, formatting, validation.

- **End-to-end tests** (Playwright, `web/scripts/e2e/`): two real browsers in one room
  prove synchronised playback, permissions, reconnects, queue, chat and moderation against
  a live backend. They are not part of `make test` because they need a running server +
  Vite dev server, a small static media server with Range support, and the system Google
  Chrome (`channel: 'chrome'`; Playwright's bundled Chromium has no H.264):

  ```sh
  E2E_BASE_URL=http://localhost:5173 E2E_ADMIN_PASSWORD=sameframe-dev \
  E2E_MEDIA_URL=http://127.0.0.1:18181 E2E_MEDIA_DIR=/path/to/media \
  npm run test:e2e          # in web/
  ```

  These specs need a server in private mode (`SAMEFRAME_MODE=private make dev`): they use
  accounts without a plan, the shared library and the stored permission flags. The product
  flows (`production.spec.ts`: shop, sign-up, demo, orders, codes, storage, seats, public
  link, end of a plan) need one in production mode. Every spec file asks `GET /api/site` and
  skips itself, saying so, when the server runs in the other mode.

  The production spec wants an **empty data directory** each time and the built SPA:

  ```sh
  SAMEFRAME_MODE=production SAMEFRAME_DATA_DIR=/path/to/empty-dir \
  SAMEFRAME_STATIC_DIR=../web/build SAMEFRAME_BIND=127.0.0.1:18081 \
  SAMEFRAME_PUBLIC_URL=http://127.0.0.1:18081 SAMEFRAME_TRUST_PROXY=true \
  SAMEFRAME_ADMIN_PASSWORD=sameframe-dev target/debug/sameframe-server     # in server/

  E2E_BASE_URL=http://127.0.0.1:18081 E2E_ADMIN_PASSWORD=sameframe-dev \
  E2E_MEDIA_URL=http://127.0.0.1:18181 E2E_MEDIA_DIR=/path/to/media \
  npm run test:e2e -- production                                           # in web/
  ```

  `SAMEFRAME_TRUST_PROXY=true` is there because of the limits per IP address (sign-ups, guest
  joins): the spec gives each person their own address in `X-Forwarded-For`, as a reverse
  proxy would. No limit is switched off. `long.mp4` must be between 8.5 and 20 MB, because the
  storage test sells a 20 MB plan.

  The media directory must contain `long.mp4` (≥ 90 s), `short.mp4` (≈ 8 s) and
  `tone.mp3`. The header of `web/scripts/e2e/room-sync.spec.ts` documents every `E2E_*`
  variable (accounts, optional live YouTube / HLS checks, headed mode, traces).
  To test the production configuration (real Content-Security-Policy, precompressed
  assets, SPA fallback) point `E2E_BASE_URL` at the server itself instead of Vite, e.g.
  `http://127.0.0.1:8080` with `SAMEFRAME_STATIC_DIR=../web/build`. `prod-walk.spec.ts`
  (`npm run test:e2e -- prod-walk`) visits every page and fails on any CSP violation,
  console error or failed request. The specs reach the room store through a hook that
  only exists when `window.__sameframeE2E` is set before load.
  Restart the server after every `npm run build`: it computes the CSP hash of the page's
  inline script once at startup, so a rebuilt page is blocked until then. The call specs
  run Chrome with fake camera and microphone devices.
- `sameframe-server --version` and `--help` print and exit; any other argument is an error.

CI (`.github/workflows/ci.yml`) runs the unit and integration tests, lint, `svelte-check`,
`npm run build` and a Docker build on every push and pull request.

## Project layout

```
server/            Rust crate `sameframe-server` (axum, tokio, sqlx/SQLite)
  migrations/      SQL migrations, embedded at compile time, run at start
  src/api/         REST handlers           src/room/      realtime core (actor per room)
  src/auth/        sessions, passwords      src/media/     URL resolve, ffprobe, processing
  src/db/          queries per aggregate    src/downloads/ yt-dlp wrapper and scheduler
  src/web.rs       static SPA serving       src/security.rs origin check, headers
  tests/           integration tests
web/               SvelteKit SPA (adapter-static, Svelte 5 runes, Tailwind v4)
  src/lib/api/     typed REST + SSE client  src/lib/room/  connection, clock, sync engine
  src/lib/player/  adapters + Player        src/lib/ui/    design-system components
  src/lib/upload/  resumable uploader       src/routes/    pages
docker/            entrypoint, healthcheck, yt-dlp fetcher used by the Dockerfile
docs/              architecture, protocol, design, and these guides
examples/          reverse-proxy and bind-mount setups
```

## Conventions

- **The protocol documents are the contract.** `server/` and `web/` never import from each
  other; they agree through [PROTOCOL.md](PROTOCOL.md) (REST, SSE, WebSocket, shared
  types). A change to the wire format starts with a change to that file, in the same pull
  request as both implementations. Its §4 records clarifications decided during
  implementation; they are binding too.
- [ARCHITECTURE.md](ARCHITECTURE.md) is the source of truth for behaviour, and its
  §11 performance rules are requirements: the playback hot path never touches the
  database or the disk; broadcasts are serialised once; the initial route ships no player
  code.
- [DESIGN.md](DESIGN.md) is the UI spec: use the tokens and the components in
  `web/src/lib/ui/`, never raw colours; design at 360 px first; disabled controls explain
  why.
- Server: `cargo fmt`, clippy clean with `-D warnings`, errors to the client through
  `ApiError` with a message that is safe to show. External programs are started with
  argument vectors and timeouts (`server/src/exec.rs`), never through a shell.
- Web: TypeScript strict, prettier + eslint, `svelte-check --fail-on-warnings`. Import
  shared modules through the `#lib/*` aliases.
- Dependencies: latest stable versions; justify every new runtime dependency.

## Adding a player adapter

Playback sources are pluggable on the web side. The interface is
`web/src/lib/player/adapter.ts` (`PlayerAdapter`): `load`, `play` (reporting
`'blocked'` when autoplay is refused), `pause`, `seek`, `setRate`, volume, a `snapshot()`
for the sync engine, `capabilities` (e.g. whether fine playback-rate nudging works), and
events (`ready`, `change`, `duration`, `ended`, `error`, `intent`). Existing adapters:
`html5.ts` (files, direct links, HLS) and `youtube.ts` (IFrame API, with intent detection
by reconciliation in `reconcile.ts`).

To add a source, for example Vimeo:

1. **Protocol**: add the value to `Media.source` in [PROTOCOL.md](PROTOCOL.md) §1 and the
   URL rule to §2.5 (`/media/resolve` classification — it must not fetch arbitrary hosts;
   a fixed oEmbed host like YouTube's is fine).
2. **Server**: classify the URL in `server/src/media/resolve.rs` and add tests there.
3. **Web**: implement `PlayerAdapter` in `web/src/lib/player/<source>.ts`, lazy-loaded
   (the third-party API script must not end up in the initial bundle), choose it in
   `Player.svelte` by `media.source`, and allow the provider's script/frame hosts in the
   server's Content-Security-Policy (`server/src/security.rs`).
4. Keep the adapter dumb: it reports state; the sync engine (`web/src/lib/room/sync.ts`)
   decides when to play, pause, seek or nudge the rate. If the provider shows its own
   controls, detect user intent the way `youtube.ts` does.

## Docker image

```sh
make docker                       # docker build -t sameframe:local .
docker build --build-arg BUILD_JOBS=8 -t sameframe:local .     # faster, needs more RAM
docker buildx build --platform linux/amd64,linux/arm64 .     # multi-arch
```

The Dockerfile has four stages: `web` (npm build, runs on the build platform), `server`
(release build; dependencies are compiled against stub sources in their own layer, so
editing server code recompiles only the crate itself), `deno` (official binary image) and
the Debian `runtime`. Build arguments are listed in
[CONFIGURATION.md](CONFIGURATION.md#build-arguments).

## Releasing

Push a tag `production-vX.Y.Z`. `.github/workflows/docker.yml` builds `linux/amd64` and
`linux/arm64` and pushes `ghcr.io/<owner>/sameframe-production` tagged `X.Y.Z`, `X.Y`, `X` (from 1.0)
and `latest`, using only the workflow's `GITHUB_TOKEN`. Bump the versions in
`server/Cargo.toml` and `web/package.json` first; `/api/health` reports the server's.
