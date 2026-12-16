# Matinee — Architecture

Matinee is a self-hosted, account-based "watch together" server. People join a room and
watch YouTube, direct video/audio links, or files from a shared server library in tight
sync. Every viewer streams the media **directly** (from YouTube, the remote host, or the
Matinee server) at their own best quality; the server only synchronises *playback state*.

This document is the source of truth for structure and behaviour. The wire contract
(REST + WebSocket) lives in [PROTOCOL.md](PROTOCOL.md); the UI spec in [DESIGN.md](DESIGN.md).

---

## 1. Goals and non-goals

**Goals**

1. Sync that feels instant and stays within ~100 ms between viewers, including on bad networks.
2. One container, one volume, zero external services. `docker compose up` and it works.
3. Closed system: no public sign-up. An admin creates accounts (or one-time invite links).
4. Room owner is in charge: kick, ban, promote, and decide who may control the player,
   edit the queue, or chat.
5. A shared media library (file manager) with resumable uploads and server-side downloads.
6. Fast, responsive UI that works equally well on a phone and a desktop.

**Non-goals (v1)**

- Screen sharing, voice or video chat (WebRTC).
- Re-streaming / proxying third-party video through the server.
- Horizontal scaling across several server instances. One process holds room state in memory.
- Guests without an account.

---

## 2. Stack

| Layer | Choice | Why |
|---|---|---|
| Server | Rust, `tokio`, `axum` | Predictable latency, tiny memory footprint, one static-ish binary |
| Database | SQLite (WAL) via `sqlx` | Zero ops, lives in the data volume, more than fast enough |
| Realtime | WebSocket, JSON text frames | Messages are tiny; JSON keeps the protocol debuggable |
| Web app | SvelteKit (static SPA), Svelte 5 runes, TypeScript | Small bundles, fast runtime |
| Styling | Tailwind CSS v4 + CSS variables (tokens) | See DESIGN.md |
| Media tools | `ffmpeg`/`ffprobe`, `yt-dlp` | Probing, remuxing, thumbnails, server-side downloads |
| Packaging | Multi-stage Dockerfile, `compose.yaml` | Single image, single `/data` volume |

Always use the latest stable versions of crates and npm packages at implementation time.

---

## 3. Repository layout

```
.
├── server/                 Rust crate `matinee-server`
│   ├── Cargo.toml
│   ├── migrations/         sqlx migrations (embedded at compile time)
│   ├── src/
│   │   ├── main.rs         bootstrap: config, db, workers, router, graceful shutdown
│   │   ├── config.rs       env parsing (MATINEE_*)
│   │   ├── error.rs        ApiError -> JSON error responses
│   │   ├── state.rs        AppState (db pool, config, room registry, event bus, job handles)
│   │   ├── db/             query modules, one per aggregate (users, rooms, files, ...)
│   │   ├── auth/           password hashing, sessions, extractors, rate limiting
│   │   ├── api/            REST handlers: auth, admin, rooms, library, uploads, downloads, events, media
│   │   ├── room/           realtime core
│   │   │   ├── protocol.rs   ClientMsg / ServerMsg serde types
│   │   │   ├── state.rs      PURE room state machine (no IO, no clock) — unit tested
│   │   │   ├── actor.rs      one tokio task per live room; owns state, fans out messages
│   │   │   ├── registry.rs   room id -> actor handle; lazy spawn, idle unload
│   │   │   └── ws.rs         WebSocket upgrade + per-connection read/write tasks
│   │   ├── media/          resolve.rs (URL classification, YouTube oEmbed), probe.rs (ffprobe),
│   │   │                   process.rs (faststart/remux/transcode/thumbnail job queue)
│   │   ├── downloads/      ytdlp.rs (process wrapper, progress parsing), worker.rs (scheduler)
│   │   └── web.rs          static SPA serving (precompressed assets, SPA fallback)
│   └── tests/              integration tests (HTTP + WebSocket against an in-process server)
├── web/                    SvelteKit SPA (adapter-static, ssr off)
│   └── src/
│       ├── lib/api/        typed REST client, SSE client
│       ├── lib/room/       connection.ts, clock.ts, sync.ts (engine), store (room state)
│       ├── lib/player/     adapter.ts (interface), html5.ts, youtube.ts, Player.svelte, controls
│       ├── lib/ui/         design-system components
│       ├── lib/upload/     resumable chunked uploader
│       └── routes/         login, invite, (app)/rooms, room/[id], library, downloads, admin, settings
├── docs/                   ARCHITECTURE, PROTOCOL, DESIGN, CONFIGURATION, DEPLOYMENT, DEVELOPMENT
├── examples/               compose files: plain, behind Caddy, behind Traefik, behind nginx
├── Dockerfile
├── compose.yaml
├── .env.example
├── Makefile                dev / build / test / docker shortcuts
├── README.md  LICENSE  CONTRIBUTING.md
└── .github/workflows/      ci.yml, docker.yml
```

Rule: `server/` and `web/` never import from each other. The only coupling is PROTOCOL.md.
In production the server serves the built SPA from `MATINEE_STATIC_DIR`; in development Vite
serves the SPA and proxies `/api` (including WebSocket upgrades) to the server.

---

## 4. Runtime topology

```
 Browser A ──┐                         ┌──────────────────────────────────────────┐
 Browser B ──┼── HTTPS (reverse proxy, │ matinee-server (single process)          │
 Browser C ──┘    optional) ──────────▶│                                          │
     │                                 │  axum router                             │
     │  /api/rooms/:id/ws  (WebSocket) │   ├─ REST  ──────────────┐               │
     │  /api/...           (REST, SSE) │   ├─ WS ─▶ room actors   │               │
     │  /api/files/:id/stream (Range)  │   ├─ file streaming      ▼               │
     │  /*                 (SPA)       │   └─ static SPA      SQLite (WAL)        │
     │                                 │                                          │
     │                                 │  background workers                      │
     │                                 │   ├─ media processing (ffmpeg/ffprobe)   │
     │                                 │   ├─ download scheduler (yt-dlp)         │
     │                                 │   └─ janitor (sessions, stale uploads)   │
     │                                 └───────────────┬──────────────────────────┘
     │                                                 │
     └── media bytes straight from YouTube / CDN       └── /data volume
         (never through the server)                        ├─ matinee.db
                                                           ├─ media/   (library files)
                                                           ├─ thumbs/
                                                           └─ tmp/     (uploads, downloads in progress)
```

---

## 5. Synchronisation design (the core)

### 5.1 Authoritative state

The server owns one `Playback` value per room:

```
Playback { media, playing, position, rate, at, seq }
```

`position` is the media time in seconds **as of server time `at`** (epoch milliseconds).
Nobody streams positions continuously. Every client derives where playback should be *right
now* from this single value:

```
target = playing ? position + (serverNow - at) / 1000 * rate : position
```

`seq` increases by one on every change. A message with a lower `seq` than the one a client
already holds is ignored.

`at` may lie slightly in the **future**. When the server starts new media with autoplay it
sets `at = now + START_LEAD_MS` (1500 ms) so that every client has time to load before the
shared clock reaches zero. While `target < 0` a client holds the player paused at 0.

### 5.2 Clock sync

Clients never trust their own wall clock. Over the room WebSocket they send
`ping {c: clientNow}` and receive `pong {c, s: serverNow}`:

```
rtt    = now - c
offset = s + rtt / 2 - now          (serverNow() = localNow() + offset)
```

The client keeps the last 8 samples and uses the offset of the sample with the lowest RTT.
It takes 5 samples 250 ms apart right after connecting, then one every 10 s. `localNow()`
is derived from `performance.now()` so system clock adjustments cannot disturb playback.

### 5.3 Client sync engine

A loop (every 500 ms, plus immediately on any playback message or player event) compares
the player with `target`:

| Situation | Action |
|---|---|
| should be playing, player paused | `play()` (with autoplay-policy fallback, see DESIGN.md) |
| should be paused, player playing | `pause()`, then seek to `position` if off by > 0.3 s |
| drift > hard threshold (1.0 s HTML5, 1.5 s YouTube) | hard seek to `target` |
| drift 0.05 s … hard threshold, adapter supports fine rates | nudge `playbackRate` by up to ±10 %, proportional to drift |
| drift < 0.05 s | restore the room rate |
| player is buffering | do nothing; correct once it resumes |

Guards: after a hard seek, no further hard seek until the player reports it has resumed
or 2 s have passed. If more than 3 hard seeks happen within 10 s (very slow connection)
the hard threshold doubles for 30 s so the viewer is not stuck in a seek loop.

Seeks rarely land exactly: decoders stall briefly after one. HTML5 hard seeks therefore
aim 0.1 s ahead of `target`, and one second after a hard seek the engine applies a single
"landing correction" if the player is still off, before handing back to rate nudging.

Measured with two browsers on one machine: median drift 4–7 ms, 90th percentile around
0.1 s, back in sync about 0.3 s after a page reload. YouTube can only be corrected by
seeking (no fine playback rates), so it stays within roughly ±0.5 s.

### 5.4 Commands and user intent

Clients with the `control` permission send `play`, `pause`, `seek`, `rate`. The server
validates, updates `Playback`, bumps `seq`, and broadcasts to **everyone including the
sender**. The sender applies its own action optimistically so controls feel instant.

Distinguishing *a person pressed pause* from *the browser or the sync engine paused the
element* is what makes or breaks this kind of app. Rules:

- **HTML5 media (files, direct links, HLS)** uses Matinee's own control bar. Intent only
  comes from those controls, keyboard shortcuts, and Media Session handlers — never from
  raw `<video>` events. A tab going to the background or a phone locking therefore never
  pauses the room.
- **YouTube** keeps its native controls (quality, captions). The adapter detects intent by
  reconciliation: a state change or a time jump (> 1 s discontinuity between two 250 ms
  polls) that was not caused by the adapter itself within the last 800 ms, while the page
  is visible, is user intent. If the user has `control` it becomes a command; otherwise the
  adapter snaps the player back to the room state. The adapter remembers the state it
  asked for: settling *into* that state is never intent (a resume that buffers for seconds
  on a slow link must not turn into a `play` command), only moving *away* from it is, and
  the self-caused window stays open while the player is still buffering its own command.
- **Server-side dedupe**: `play` while already playing within 1 s of the expected position,
  `pause` while already paused, and `seek` within 0.5 s of the expected position are
  dropped. Even a misbehaving client cannot create a feedback loop.
- **Unconfirmed optimism**: an optimistic local change that no broadcast or error confirms
  within 1.5 s (the server deduplicated it) is reverted to the last server state; seeks
  within 0.5 s of the current target are not sent at all.
- **Blocked autoplay**: while a browser refuses to start playback, every play/pause
  gesture on that client means "join playback" locally and sends nothing to the room.
- **Stale commands**: every command carries the `seq` the client last saw. If *someone
  else* changed playback since then (or the media changed), the command is dropped — first
  writer wins. A user's own rapid follow-ups are never dropped.

### 5.5 Room actor

Each live room is one tokio task owning `RoomState`. Connections talk to it through an
`mpsc` channel; it talks back through one bounded `mpsc` per connection. An outgoing
message is serialised **once** and shared (`Arc<str>`) across all recipients. A connection
whose outbound queue is full is dropped (it will reconnect and receive a fresh `hello`).

The state machine in `room/state.rs` is pure: `fn apply(&mut self, now_ms, actor, cmd) ->
Vec<Effect>`. All timing is passed in, so the sync logic is unit-testable without sockets.

Persistence never blocks the hot path: queue and settings changes are written immediately
on a spawned task; the playback snapshot is flushed at most every 5 s when dirty and when
the room empties. An empty room's actor unloads after 60 s. After a restart a room resumes
paused at its last known position.

---

## 6. Accounts, roles, permissions

### 6.1 Global

- Roles: `admin`, `user`. There is no self-registration.
- First start: if no admin exists, one is created from `MATINEE_ADMIN_USERNAME` /
  `MATINEE_ADMIN_PASSWORD`; if the password is unset a random one is generated and printed
  once to the log.
- Admin creates users directly, or creates **invite links** (single- or multi-use, with an
  expiry and preset permissions) that let someone choose their own username and password.
- Per-user capability flags (admins implicitly have all):

| Flag | Allows |
|---|---|
| `canCreateRooms` | create rooms |
| `canUpload` | upload files, create folders |
| `canDownload` | queue server-side URL downloads |
| `canManageLibrary` | rename / move / delete files and folders owned by others |

- Admin can disable an account (sessions are revoked, open sockets closed), reset a
  password, or delete the account.

### 6.2 Sessions

Opaque 256-bit random token in an `HttpOnly; SameSite=Lax; Path=/` cookie (`Secure` when the
public URL is https). Only its SHA-256 is stored. Sliding expiry (default 30 days). Cookie
auth means WebSocket upgrades and `<video src>` requests are authenticated with no extra
plumbing. Passwords are hashed with Argon2id.

### 6.3 Rooms

- Room roles: `owner` (creator), `moderator`, `member`. A global admin is treated as owner
  in every room.
- Room permissions: `control` (play/pause/seek/rate), `queue` (add/remove/reorder/skip),
  `chat`. The room has defaults for members; the owner can override each permission per
  member (`true`, `false`, or `null` = follow room default). Owner and moderators always
  have all three.
- Owner / moderator actions: kick, ban, unban, set per-member permissions. Owner only:
  promote/demote moderators, rename, change settings, lock, delete, transfer ownership.
  Moderators cannot act on the owner or on other moderators.
- Any signed-in user with the link can join unless banned or the room is `locked`.
  `listed` rooms appear on everyone's dashboard.

---

## 7. Media sources

| Source | Playback | Notes |
|---|---|---|
| `youtube` | YouTube IFrame Player API | Title/thumbnail via YouTube oEmbed (fixed host). Viewer picks quality in the native player. |
| `file` | `<video>`/`<audio>` → `/api/files/:id/stream` | Library file, HTTP Range, cookie-authenticated. |
| `direct` | `<video>`/`<audio>` → remote URL | Any http(s) link to a media file. Loaded straight from the remote host. |
| `hls` | `hls.js` (lazy-loaded) or native HLS on Safari | `.m3u8` links. |

Anything else (a page on some video site) cannot be embedded generically. The UI then
offers **"Download to library"**, which hands the URL to yt-dlp (§9), provided the user has
`canDownload`. The adapter interface (`web/src/lib/player/adapter.ts`) is the extension
point for further embeds (Vimeo, Twitch, SoundCloud…).

URL classification is done server-side without fetching arbitrary hosts (no SSRF surface):
YouTube URL patterns → `youtube`; path ends in `.m3u8` → `hls`; known audio extensions →
`direct`/audio; other http(s) URLs → `direct`/video.

---

## 8. Library (file manager)

- One library shared by all accounts. Folders form a tree; files live in a folder or at root.
- Everyone can browse and play. `canUpload` creates; owners, `canManageLibrary` and admins
  rename / move / delete.
- Only audio and video are accepted. The type is decided by `ffprobe`, not by extension.
- On disk a file is stored under its id (`media/ab/abcdef…ext`), never under a user-supplied
  name, so path traversal is impossible by construction.

### 8.1 Resumable uploads

Chunked protocol (see PROTOCOL.md): create → `PATCH` raw chunks at an offset → complete.
Chunks are streamed to disk, never buffered in memory. The client can ask for the received
byte count and resume after a network drop or page reload. Stale uploads are deleted after
24 h.

### 8.2 Processing pipeline

After an upload or download completes, a job (bounded concurrency, default 1) runs:

1. `ffprobe` → container, codecs, duration, dimensions. No audio or video stream → reject.
2. Classify browser compatibility:
   - `ok` — MP4/MOV with H.264/AV1 + AAC/MP3/Opus, WebM with VP8/VP9/AV1 + Opus/Vorbis,
     MP3/M4A/OGG/Opus/FLAC/WAV audio.
   - `remux` — web-safe codecs in a non-web container (typically MKV) → stream-copy into
     MP4 automatically (seconds, lossless).
   - `transcode` — anything else (HEVC, AC-3, …). Flagged in the UI with a **Convert**
     action that runs an H.264/AAC transcode on demand. Never automatic: it is expensive.
3. MP4 whose `moov` atom is at the end → rewrite with `+faststart` (stream copy) so playback
   starts after a single request.
4. Thumbnail: a frame at 10 % of the duration (video) or embedded cover art (audio) → WebP.

File status is `processing` → `ready` | `failed`; changes are pushed over SSE.

### 8.3 Streaming

`GET /api/files/:id/stream` supports `Range`, `If-Range`, `ETag`, and sends
`Cache-Control: private, max-age=3600`. Files are read with large async chunks straight from
disk. Compression is disabled on this route.

---

## 9. Server-side downloads

A user with `canDownload` submits a URL, a target folder, a quality cap, and when to start:
**now**, **at a given time**, or **on hold** (start manually later). The job is stored in
SQLite and survives restarts. A scheduler runs up to `MATINEE_DOWNLOAD_CONCURRENCY` jobs.

- Engine: `yt-dlp`, invoked with an argument vector (no shell), `--no-playlist`, a format
  selector that prefers H.264 + AAC in MP4 at or below the chosen height, and a maximum
  file size.
- **Video only**: a probe (`yt-dlp --dump-json`) runs first; a result without a video
  stream is rejected. After the download `ffprobe` must confirm a video stream or the file
  is deleted and the job fails.
- Progress (percent, speed, ETA) is parsed from yt-dlp's output and pushed over SSE.
- Cancel kills the process and removes partial files. Failed jobs can be retried.
- Only `http`/`https` URLs. Hosts that resolve to loopback/private/link-local addresses are
  refused unless `MATINEE_ALLOW_PRIVATE_DOWNLOADS=true`.
- The finished file enters the processing pipeline (§8.2) and appears in the chosen folder.

---

## 10. Data model

SQLite, WAL, `synchronous=NORMAL`, `foreign_keys=ON`, `busy_timeout=5000`. Ids are random
URL-safe strings; times are epoch milliseconds (INTEGER); booleans are INTEGER 0/1.

```
users         id, username (unique, nocase), display_name, password_hash, role,
              can_create_rooms, can_upload, can_download, can_manage_library,
              disabled, avatar_color, created_at, last_seen_at
sessions      token_hash (pk), user_id →users, created_at, expires_at, last_used_at, user_agent
invites       code (pk), created_by →users, can_create_rooms, can_upload, can_download,
              can_manage_library, max_uses, uses, expires_at, created_at
rooms         id (pk, 10-char slug), name, owner_id →users, listed, locked,
              default_control, default_queue, default_chat, autoplay_next,
              playback (JSON snapshot), created_at, last_active_at
room_members  room_id →rooms, user_id →users, role ('moderator'|'member'),
              can_control, can_queue, can_chat  (NULL = follow room default),
              banned, joined_at, last_seen_at          pk (room_id, user_id)
queue_items   id (pk), room_id →rooms, sort (REAL), media (JSON), added_by →users, added_at
folders       id (pk), parent_id →folders NULL, name, created_by →users, created_at
              unique (parent_id, name)
files         id (pk), folder_id →folders NULL, name, storage_path, size, mime, kind,
              duration, width, height, video_codec, audio_codec, container,
              compat ('ok'|'transcode'), status ('processing'|'ready'|'failed'), error,
              has_thumb, owner_id →users, source ('upload'|'download'), source_url, created_at
uploads       id (pk), user_id →users, folder_id, name, size, received, created_at, updated_at
downloads     id (pk), url, title, thumbnail, folder_id, quality, status, progress, speed,
              eta, error, file_id →files NULL, start_at NULL, created_by →users,
              created_at, started_at, finished_at
```

Deleting a user reassigns nothing: their rooms are deleted, their files are kept (owner set
to NULL). Deleting a folder deletes its contents recursively (confirmed in the UI).

---

## 11. Performance rules

These are requirements, not suggestions.

1. The playback hot path (command → broadcast) touches no database and no disk.
2. One serialisation per broadcast; per-connection bounded queues; slow consumers dropped.
3. `TCP_NODELAY` on; WebSocket per-message compression off (payloads are < 1 KB).
4. Static assets are fingerprinted, precompressed (brotli + gzip) at build time, and served
   with `Cache-Control: public, max-age=31536000, immutable`; `index.html` is `no-cache`.
5. The SPA's initial route ships no player code: `hls.js` and the YouTube API load only when
   a room needs them. Routes are code-split.
6. Media bytes for third-party sources never pass through the server.
7. Library files are made fast-start and web-safe once, at ingest, not at play time.
8. SQLite: single pool, WAL, prepared statements; no N+1 queries in list endpoints.
9. Allocator: `mimalloc`. Release profile: `lto = "thin"`, `codegen-units = 1`, `strip`.
10. The client reconnects on its own (backoff 0.5 s → 8 s) and resynchronises from `hello`.

---

## 12. Security

- Argon2id passwords; hashed session tokens; login rate limit (per IP + username).
- `Origin` must match the public URL on all state-changing requests and on WebSocket upgrade.
- Security headers on every response: `X-Content-Type-Options: nosniff`,
  `Referrer-Policy: same-origin`, and a Content-Security-Policy: scripts from self, the
  hashed SvelteKit bootstrap and the YouTube IFrame API only (no `unsafe-eval`, no inline
  scripts); stylesheets from self (`style-src-elem 'self'`; inline `style=""` attributes
  are allowed because Svelte sets them); frames from YouTube only; images, media and
  XHR from self and any http(s) origin (plain-http sources only matter on plain-http
  installs — browsers block mixed content on https); `blob:` media for hls.js;
  `worker-src 'self'`, `object-src 'none'`, `frame-ancestors 'none'`.
- All user text (names, chat, titles, file names) is rendered as text, never as HTML.
- Uploads: size cap, type verified by `ffprobe`, stored under generated names.
- External processes are spawned with argument vectors, with timeouts, never via a shell.
  ffmpeg and ffprobe run with `-protocol_whitelist file` and a fixed demuxer whitelist, and
  blobs are stored under server-chosen names, so a crafted upload (an HLS playlist, a
  concat script) cannot make them fetch URLs or read other files.
- Argon2 work is bounded by a global semaphore; login is rate limited per IP + username
  and per IP; auth request bodies are capped at 8 KiB.
- Disk guards: a free-space reserve, reservation of bytes owed by open uploads, a cap of
  20 open uploads per user, and running downloads stopped when the reserve is crossed.
- At most 8 WebSocket connections per user per room; queue persistence is coalesced.
- Known limits: (1) the private-address check for downloads runs before yt-dlp starts and
  cannot see redirects or manifest URLs it follows later — `canDownload` therefore means
  "may make the server fetch URLs"; give it to trusted users, and isolate the container's
  network if that matters. (2) Any room member's client may report that the current item
  ended, or its duration while unknown, so a member can skip an item; accounts are
  admin-created and owners can ban.
- Per-connection WebSocket rate limits; message size cap 16 KB.
- Runs as a non-root user in the container.

---

## 13. Configuration

All via environment variables (full reference in `docs/CONFIGURATION.md`). Paths below are
the Docker image's values; the bare binary defaults to `./data` and `./public`.

| Variable | Default | Purpose |
|---|---|---|
| `MATINEE_BIND` | `0.0.0.0:8080` | listen address |
| `MATINEE_DATA_DIR` | `/data` | database, media, thumbnails, temp |
| `MATINEE_STATIC_DIR` | `/app/public` | built SPA |
| `MATINEE_PUBLIC_URL` | *(unset)* | e.g. `https://watch.example.com`; enables `Secure` cookies and strict origin checks |
| `MATINEE_ADMIN_USERNAME` | `admin` | first-run admin |
| `MATINEE_ADMIN_PASSWORD` | *(generated)* | first-run admin password |
| `MATINEE_SESSION_DAYS` | `30` | session lifetime |
| `MATINEE_MAX_UPLOAD_MB` | `20480` | per-file upload cap |
| `MATINEE_MAX_DOWNLOAD_MB` | `20480` | per-download cap |
| `MATINEE_DOWNLOAD_CONCURRENCY` | `2` | parallel yt-dlp jobs |
| `MATINEE_PROCESS_CONCURRENCY` | `1` | parallel ffmpeg jobs |
| `MATINEE_MIN_FREE_MB` | 1 GiB or 1 % of the disk | free space always kept in reserve |
| `MATINEE_ALLOW_PRIVATE_DOWNLOADS` | `false` | allow downloads from private addresses |
| `MATINEE_TRUST_PROXY` | `false` | read client IP from `X-Forwarded-For` |
| `MATINEE_LOG` | `info` | log level |

---

## 14. Testing strategy

- **Server unit tests**: room state machine (permissions, dedupe, stale `seq`, queue
  advance, lead-in), URL classification, yt-dlp progress parsing, compat classification.
- **Server integration tests**: auth flows, admin user management, room lifecycle, two
  WebSocket clients exchanging play/pause/seek, kick/ban, upload resume, Range streaming.
- **Web unit tests** (vitest): clock offset selection, sync decision function, URL parsing,
  upload chunk planning.
- **End-to-end smoke** (Playwright, two browser contexts): log in as two users, join a
  room, play a library file, assert both players are within 0.5 s; pause on one, assert
  the other pauses; revoke `control`, assert the control is refused.
- **CI**: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, `npm run check`,
  `npm test`, `npm run build`, Docker build.
