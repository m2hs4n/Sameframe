# Deployment

- [Docker Compose (recommended)](#docker-compose-recommended)
- [docker run](#docker-run)
- [Reverse proxy and HTTPS](#reverse-proxy-and-https)
- [Voice and video calls](#voice-and-video-calls)
- [Bare metal (systemd)](#bare-metal-systemd)
- [Resource expectations](#resource-expectations)
- [Storage layout](#storage-layout)
- [Backup and restore](#backup-and-restore)
- [Lost admin password](#lost-admin-password)
- [Upgrading](#upgrading)
- [Security checklist](#security-checklist)

Sameframe is one process with one data directory. It needs no database server, cache or
message broker. The container image bundles everything it calls at runtime: `ffmpeg` /
`ffprobe`, `yt-dlp` and `deno` (yt-dlp's JavaScript runtime for YouTube).

## Docker Compose (recommended)

```sh
git clone <this repository> sameframe && cd sameframe
docker compose up -d
docker compose logs sameframe | grep -A3 "first admin"
```

Open <http://localhost:8080> and sign in as `admin` with the password from the log. The
first build takes a few minutes (it compiles the server and the web app); later starts
are instant.

To configure, `cp .env.example .env`, edit, then `docker compose up -d` again. All
variables are described in [CONFIGURATION.md](CONFIGURATION.md).

To use a published image instead of building, edit `compose.yaml`: comment out
`build: .` and uncomment `image: ghcr.io/OWNER/sameframe-production:latest` (replace `OWNER` with the
GitHub account that publishes it).

## docker run

```sh
docker build -t sameframe .
docker run -d --name sameframe --restart unless-stopped \
  -p 8080:8080 \
  -v sameframe-data:/data \
  sameframe
docker logs sameframe 2>&1 | grep -A3 "first admin"
```

The image:

- runs as the non-root user `sameframe` (uid/gid **1000**) under `tini`;
- stores everything in the volume `/data` (`VOLUME /data`);
- listens on `8080` and has a `HEALTHCHECK` on `/api/health`;
- stops cleanly on `docker stop` (SIGTERM: open rooms are saved, sockets closed with
  "server shutting down" so browsers reconnect when it is back, running ffmpeg / yt-dlp
  processes are killed and their jobs resume after the restart).

For a host directory instead of a named volume see
[examples/bind-mount](../examples/bind-mount/README.md) (ownership, `user:`, PUID/PGID).

## Reverse proxy and HTTPS

Browsers only allow some features (camera and microphone for calls, clipboard, reliable
autoplay on phones, Media Session in some browsers) on secure origins, and session cookies should never travel in clear
text over the internet: put Sameframe behind an HTTPS reverse proxy for anything beyond a
LAN.

Ready-to-copy setups:

| Proxy | Example |
|---|---|
| Caddy (automatic HTTPS, simplest) | [examples/caddy](../examples/caddy/README.md) |
| Traefik v3 (labels) | [examples/traefik](../examples/traefik/README.md) |
| nginx | [examples/nginx](../examples/nginx/README.md) |

Whatever the proxy, it must:

1. **Proxy WebSockets** on `/api/rooms/<id>/ws` (HTTP/1.1 `Upgrade`). Connections are
   long-lived; the server pings every 15 s, so an idle timeout of a minute or more is
   enough, but an hour is safer.
2. **Not buffer Server-Sent Events** on `/api/events`. Sameframe sends
   `X-Accel-Buffering: no` (honoured by nginx); other proxies stream `text/event-stream`
   by default. A keep-alive comment is sent every 20 s.
3. **Accept request bodies of at least 64 MiB** for upload chunks (`PATCH /api/uploads/…`),
   and allow a slow client enough time to send one.
4. **Pass `Host` and `Origin` unchanged.** Sameframe rejects state-changing requests whose
   `Origin` does not match (CSRF protection).
5. **Pass `Range` / `If-Range`** through on `/api/files/<id>/stream`, and not compress
   media responses.

And Sameframe should be told about the proxy:

```sh
SAMEFRAME_PUBLIC_URL=https://watch.example.com
SAMEFRAME_TRUST_PROXY=true
```

Only enable `SAMEFRAME_TRUST_PROXY` when the container can be reached **only** through the
proxy (no published port, or published on `127.0.0.1`), otherwise clients could forge
their IP for the login rate limiter.

Serving Sameframe under a sub-path (`https://example.com/sameframe/`) is not supported; use
a dedicated (sub)domain.

## Voice and video calls

Every room has an optional call (who may join is the room's **call** permission). Calls
are **peer-to-peer** WebRTC: each participant's browser connects directly to every other
participant's, and audio and video never pass through Sameframe. The server only relays the
small signalling messages over the room's WebSocket, so no extra port, proxy rule or CPU
is needed on the Sameframe side. The participants of a call do learn each other's IP
addresses, as with any peer-to-peer call.

### HTTPS is required

Browsers only give a page the camera and microphone on a secure origin: `https://…`, or
`http://localhost`. A LAN install opened as `http://192.168.1.20:8080` therefore cannot
use calls; the rest of Sameframe works, and the room explains this instead of failing.
Put Sameframe behind HTTPS — the [Caddy example](../examples/caddy/README.md) is the
quickest way. A self-signed certificate works only if every browser trusts it.

### STUN and TURN

To find a path between two browsers, WebRTC asks a **STUN** server for each one's public
address. By default Sameframe hands out Google's public STUN server
(`stun:stun.l.google.com:19302`); it learns the participants' IP addresses and nothing
else. Point `SAMEFRAME_ICE_SERVERS` at your own STUN server (coturn is one) or set it to
`[]` to remove it — see [CONFIGURATION.md](CONFIGURATION.md#voice-and-video-calls).

STUN is enough for most connections. Some pairs cannot connect directly: one side behind
a symmetric NAT, many mobile carriers (CGNAT), corporate or university networks that
block UDP. Typically that is a noticeable minority of pairs. They need a **TURN relay**,
a server that forwards their media. Configure one with `SAMEFRAME_TURN_URLS` +
`SAMEFRAME_TURN_SECRET`; Sameframe then gives every participant credentials valid for 12
hours. [examples/turn](../examples/turn/README.md) runs coturn next to Sameframe.

What a relay costs: it forwards the call's full bitrate for every relayed pair, in both
directions — roughly up to 0.7 Mbit/s per direction per pair with the camera on (video is
capped per peer, lower in calls of more than four peers), a few dozen kbit/s with audio
only. Pairs that connect directly use nothing. A small VPS handles a few relayed calls
easily; watch its monthly traffic allowance.

Ports for coturn (host firewall, and forwarded by the router if the host is behind one):

| Port | Protocol | For |
|---|---|---|
| 3478 | udp and tcp | STUN and TURN |
| 5349 | tcp | TURN over TLS (`turns:`), optional; helps on networks that only let TLS out |
| relay range, e.g. 49160–49359 | udp | the relayed media itself (coturn `min-port` / `max-port`) |

coturn picks a port from the relay range for every relayed connection and advertises it
to the other browser, which then sends media straight to it. Docker's port publishing
must therefore cover the **whole range** explicitly (`"49160-49359:49160-49359/udp"`),
together with `external-ip` set to the host's public address because the container
itself only sees its bridge address — or run coturn with `network_mode: host`. Publishing
only 3478 gives the classic symptom: credentials work, but no media flows.

### Call size

A call is a full mesh: with *n* people, each one uploads their camera and microphone
*n − 1* times and downloads *n − 1* streams. `SAMEFRAME_CALL_MAX` (default 8, at most 16)
caps it. Raising it far is a bad idea: at 8 people each participant already sends seven
copies of their video (the per-peer bitrate drops above four peers to keep this within
a typical home upload), and phones run hot encoding that many streams. Rooms can hold
more viewers than the call; the others simply watch.

### Troubleshooting calls

- **"Calls need HTTPS"** (or the camera/microphone button is disabled): the page is open
  over plain `http://` on an address other than `localhost`. Serve Sameframe over HTTPS.
- **Camera or microphone blocked**: the browser asked once and the person said no, or the
  operating system denies the browser access. Allow it in the site settings (the icon
  left of the address bar) and in the OS privacy settings, then rejoin.
- **Works on Wi-Fi but not on mobile data** (or not from an office network), or connects
  for some people but not others: those pairs cannot connect directly — set up a TURN
  relay. Without TURN there is nothing else to tune.
- **Connects but one-way or no audio/video, only for relayed pairs**: the relay port range
  is blocked by a firewall or not published by Docker, or `external-ip` is wrong. Check
  that the whole UDP range is open and published, then test with the Trickle ICE page as
  described in [examples/turn](../examples/turn/README.md#verify-the-relay).
- **TURN never used**: the credentials do not match (coturn logs `401`): the secret in
  coturn's `static-auth-secret` and `SAMEFRAME_TURN_SECRET` must be identical, and the
  host's clock must be correct (credentials carry an expiry time).
- **Echo**: someone is listening on speakers; headphones fix it. The film's sound and the
  call have separate volumes.

## Bare metal (systemd)

Requirements: `ffmpeg` and `ffprobe` (with libx264, libwebp and the native AAC encoder —
distribution packages have them), `yt-dlp` (recent; distribution packages are often too
old for YouTube) and `deno` on the `PATH` of the service user for YouTube downloads.

Build (needs Rust ≥ 1.88 and Node.js 22.12 or newer):

```sh
make build        # web/build and server/target/release/sameframe-server
sudo install -Dm755 server/target/release/sameframe-server /opt/sameframe/sameframe-server
sudo mkdir -p /opt/sameframe/public && sudo cp -r web/build/. /opt/sameframe/public/
sudo useradd --system --home /var/lib/sameframe --create-home --shell /usr/sbin/nologin sameframe
```

`/etc/systemd/system/sameframe.service`:

```ini
[Unit]
Description=Sameframe watch-together server
After=network-online.target
Wants=network-online.target

[Service]
User=sameframe
Group=sameframe
WorkingDirectory=/var/lib/sameframe
ExecStart=/opt/sameframe/sameframe-server
Environment=SAMEFRAME_DATA_DIR=/var/lib/sameframe
Environment=SAMEFRAME_STATIC_DIR=/opt/sameframe/public
Environment=SAMEFRAME_BIND=127.0.0.1:8080
Environment=SAMEFRAME_PUBLIC_URL=https://watch.example.com
Environment=SAMEFRAME_TRUST_PROXY=true
# Optional: EnvironmentFile=/etc/sameframe.env
Restart=on-failure
TimeoutStopSec=20
# Hardening
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
ReadWritePaths=/var/lib/sameframe
PrivateTmp=true

[Install]
WantedBy=multi-user.target
```

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now sameframe
journalctl -u sameframe | grep -A3 "first admin"
```

yt-dlp keeps its cache in `~/.cache` of the service user (here `/var/lib/sameframe/.cache`)
and reads `~/.config/yt-dlp/config` — see
[CONFIGURATION.md](CONFIGURATION.md#yt-dlp-configuration-cookies-proxy).

## Resource expectations

- **CPU**: synchronisation is negligible. Viewers stream media directly from YouTube /
  the remote host, or from Sameframe's disk for library files (plain file reads, no
  transcoding at play time). CPU is used by ffmpeg when files are ingested (remux and
  thumbnails take seconds) and heavily by an explicit **Convert** (an H.264 transcode,
  minutes to hours depending on length and cores). `SAMEFRAME_PROCESS_CONCURRENCY` caps it.
- **Memory**: the server itself needs a few tens of MiB. ffmpeg conversions and yt-dlp
  merges add a few hundred MiB while they run. 512 MiB for the container is comfortable
  for small groups; 1 GiB if you convert large files.
- **Bandwidth**: only for library files — every viewer streams the file from your server,
  so 4 viewers of an 8 Mbit/s file need 32 Mbit/s of upload. YouTube and direct links cost
  the server nothing, and so do calls (peer-to-peer) unless a TURN relay runs on the same
  host — see [Voice and video calls](#voice-and-video-calls).
- **Disk**: the library plus temporary space for uploads and downloads in progress (a
  download or conversion briefly needs up to twice the file size).
- **Scaling**: one process holds room state in memory; run one instance per data
  directory. It does not scale horizontally (by design).

## Storage layout

```
/data                     (SAMEFRAME_DATA_DIR)
├── sameframe.db            SQLite database (WAL mode: also sameframe.db-wal, sameframe.db-shm)
├── media/ab/<id>.<ext>   library files, named by id — never by user input
├── thumbs/ab/<id>.webp   thumbnails
├── tmp/                  uploads and downloads in progress, processing outputs
├── cache/yt-dlp/         yt-dlp cache          (image: also cache/deno/)
├── config/               image only: yt-dlp config (config/yt-dlp/config), cookies
└── bin/                  image only: yt-dlp from SAMEFRAME_YTDLP_AUTO_UPDATE
```

All of it must be on **one filesystem**: finished uploads, downloads and conversions are
moved into `media/` with a rename. Do not mount `media/` separately; move the whole data
directory if you need more space. The server process needs write access to all of it.

There is no "import a folder of existing files" feature: the library only contains what
was uploaded through the UI or downloaded by the server. Files dropped into `media/` by
hand are ignored. To bring an existing collection in, upload it (uploads are resumable
and limited only by `SAMEFRAME_MAX_UPLOAD_MB` and free disk).

## Backup and restore

Back up the whole data directory. Everything that matters is in `sameframe.db` (accounts,
rooms, library metadata, download jobs) and `media/` + `thumbs/` (the files). `tmp/`,
`cache/` and `bin/` can be skipped.

The database runs in WAL mode, so a plain copy of `sameframe.db` alone while the server
runs can miss recent writes. Either:

**A. Stop, copy, start** (simplest, a few seconds of downtime):

```sh
docker compose stop sameframe
docker run --rm -v sameframe-production_sameframe-data:/data -v "$PWD":/backup debian:trixie-slim \
  tar -C /data -czf /backup/sameframe-$(date +%F).tar.gz --exclude=./tmp --exclude=./cache .
docker compose start sameframe
```

(`sameframe-production_sameframe-data` is the volume name compose creates; check with
`docker volume ls`.)

**B. Online**: take a consistent database snapshot with SQLite's backup API, then copy
the media while the server keeps running (files are only ever added or removed, never
modified in place):

```sh
docker run --rm -v sameframe-production_sameframe-data:/data -v "$PWD":/backup alpine:3 sh -c \
  'apk add --no-cache sqlite >/dev/null &&
   sqlite3 /data/sameframe.db ".backup /backup/sameframe.db" &&
   tar -C /data -czf /backup/media.tar.gz media thumbs'
```

With a bind mount ([examples/bind-mount](../examples/bind-mount/README.md)) use the host's
`sqlite3 data/sameframe.db ".backup backup.db"` and `rsync -a data/media data/thumbs …`.

**Restore**: stop Sameframe, put the files back into an empty data directory/volume
(`sameframe.db`, `media/`, `thumbs/`; delete stale `sameframe.db-wal` / `-shm` if you restore
a `.backup` snapshot), make sure the container user owns them (uid 1000 by default), and
start it again.

## Lost admin password

Another admin can reset any password under **Admin → Users**. If no admin can sign in,
use the first-run bootstrap, which creates an admin whenever **none exists**:

```sh
# 1. Temporarily demote all admins (Python is in the image; the change is WAL-safe).
docker compose exec sameframe python3 -c \
  "import sqlite3; c=sqlite3.connect('/data/sameframe.db'); c.execute(\"UPDATE users SET role='user' WHERE role='admin'\"); c.commit()"

# 2. Restart with a free username for a rescue admin: set SAMEFRAME_ADMIN_USERNAME=rescue
#    in .env (create the file if needed). Its generated password is logged.
docker compose up -d --force-recreate
docker compose logs sameframe | grep -A3 "first admin"
```

3. Sign in as `rescue`, open **Admin → Users**, make your old account an admin again
   and reset its password, sign in with it, then delete `rescue`. Remove the variable from
   `.env` again. Any other demoted admins are promoted back the same way.

## Upgrading

```sh
git pull
docker compose up -d --build        # or: docker compose pull && docker compose up -d
```

Database migrations are embedded in the binary and run automatically at start. Back up
first (see above): migrations are forward-only. Open rooms reconnect by themselves after
the restart and resume where they were, paused.

yt-dlp needs updates more often than Sameframe (sites change). Either rebuild the image
(`docker compose build --no-cache` picks up the latest yt-dlp), or set
`SAMEFRAME_YTDLP_AUTO_UPDATE=true` and simply restart the container when downloads start
failing.

## Security checklist

- [ ] `SAMEFRAME_PASSWORD_MIN_LENGTH` is not lowered (default `8`). In private mode the default
      is `1`, which accepts any password and is meant for use among friends: raise it there.
      Login attempts are rate limited either way.
- [ ] HTTPS in front of Sameframe, with `SAMEFRAME_PUBLIC_URL=https://…` set (enables
      `Secure` cookies and exact origin matching).
- [ ] The container port is not reachable from the internet except through the proxy
      (`127.0.0.1:8080:8080` or no `ports:`), then `SAMEFRAME_TRUST_PROXY=true`.
- [ ] The generated admin password was changed after the first sign-in (Profile → Change
      password), or `SAMEFRAME_ADMIN_PASSWORD` was removed from `.env` after first start.
- [ ] Only trusted users have **Download** (they make the server fetch URLs) and **Manage
      library**. Invite links expire and are limited in uses. The private-address check
      runs before yt-dlp starts and cannot see redirects it follows later, so on a host
      with sensitive internal services put the container on an isolated network.
- [ ] With a TURN relay: `SAMEFRAME_TURN_SECRET` is long and random (`openssl rand -hex 32`)
      and never the admin password (or any other password), and the relay may only reach
      public addresses (coturn `denied-peer-ip` for loopback, private and link-local
      ranges, `no-multicast-peers`, as in [examples/turn](../examples/turn/README.md)), so
      it cannot be used to reach your internal network.
- [ ] `SAMEFRAME_ALLOW_PRIVATE_DOWNLOADS` stays `false` unless you need it — otherwise
      users with Download can make the server fetch from your internal network.
- [ ] Upload / download size caps (`SAMEFRAME_MAX_UPLOAD_MB`, `SAMEFRAME_MAX_DOWNLOAD_MB`)
      fit your disk.
- [ ] Production mode: the container sits on a network of its own (downloads make the server
      fetch URLs for strangers), Stripe was tried with test keys before live ones, terms
      and privacy texts are written, and sign-up is closed when you do not want new
      accounts. See [examples/production](../examples/production/README.md).
- [ ] Public room links are allowed (Admin → Site, private mode) only if you are fine with
      room owners letting people without an account watch what their room plays.
- [ ] Backups of the data directory are scheduled and a restore was tested.
- [ ] The image is rebuilt or pulled regularly for Debian, ffmpeg and yt-dlp updates.

What Sameframe does itself: Argon2id password hashes, only SHA-256 hashes of session tokens
stored, `HttpOnly; SameSite=Lax` cookies, login rate limiting per IP and username, an
`Origin` check on every state-changing request and WebSocket upgrade, a strict
Content-Security-Policy, files stored under generated names, external tools started with
argument vectors (never a shell) and with timeouts, a non-root container user.
