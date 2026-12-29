# Sameframe Production

The edition of [Sameframe](https://github.com/m2hs4n/Sameframe) you can put online and sell:
a "watch together" site where anyone signs up, tries a demo room and buys one of **your**
plans. People create a room, send the link, and watch YouTube videos, video and audio links
or their own uploaded files in tight sync with friends — on phones and desktops.

You run it and you are the seller. You define the plans (price, period, storage, people
per room, rooms, downloads, calls, public links), take payment by card through Stripe, by
any method you confirm by hand, or with voucher codes, and the server enforces what each
plan includes. It is one container with one data volume: no external database, no third
party in the middle. Every viewer streams the media directly at their own best quality;
the server only keeps everyone's playback position in step.

> **Two editions, two version lines.** This branch, `production`, is Sameframe Production
> (releases `production-v…`, image `sameframe-production`). The self-hosted edition for a
> private group of friends — invite-only, no plans, one shared library — lives on the
> [`main`](https://github.com/m2hs4n/Sameframe/tree/main) branch (releases `v…`). Fixes to
> what both share are made on `main` and merged here.

<!-- screenshots -->
<p align="center">
  <img src="docs/screenshots/landing.png" alt="The landing page visitors see: headline, sign-up and a drawing of two screens in sync" width="72%">
</p>
<p align="center">
  <img src="docs/screenshots/plans.png" alt="A customer's Plans page: the current plan with storage and rooms used, and the plans to renew or switch to" width="72%">
</p>
<p align="center">
  <img src="docs/screenshots/room.png" alt="A Sameframe room on desktop: player, chat and queue" width="72%">
  <img src="docs/screenshots/room-phone.png" alt="The same room on a phone" width="22%">
</p>
<p align="center">
  <img src="docs/screenshots/library.png" alt="The shared media library" width="72%">
</p>
<!-- /screenshots -->

Screenshots show scenes from Big Buck Bunny / Sintel / Tears of Steel / Elephants Dream © Blender Foundation (CC BY).

## Features

- **Tight sync.** A server-side clock and a client sync engine keep viewers within about
  a tenth of a second: small drifts are corrected by nudging the playback speed, large
  ones by seeking. Reconnects resynchronise on their own; a phone locking or a tab in the
  background never pauses the room.
- **Many sources.** YouTube, direct video/audio links, HLS (`.m3u8`) streams, and files
  from the shared library. YouTube has two players and each viewer picks one: YouTube's
  own (the default: its quality and subtitle menus, a click on the video acts for everyone
  with control) or Sameframe's control bar (clicks on the video do nothing).
- **Subtitles, each viewer their own.** Tracks are stored with each library film — taken
  from the file, added as `.srt` / `.vtt` / `.ass` / `.ssa` (Persian and Arabic files in
  Windows-1256 are detected, with an encoding fix when the text looks wrong) or fetched
  with a download — and every viewer picks a track, size and timing for themself. Drawn by
  Sameframe, right-to-left lines included; a file from your own device works too.
- **Room owner in charge.** Kick, ban, lock the room, promote moderators, transfer
  ownership, and decide per room and per person who may control the player, edit the
  queue or chat.
- **Shared queue and chat** with auto-advance, drag-to-reorder and system messages.
- **Voice and video calls** while you watch: peer-to-peer (the media never touches the
  server), up to 8 people per room by default, microphone and camera allowed per person
  like the other room permissions. Needs HTTPS; an optional TURN relay helps people on difficult networks.
- **Emoji reactions** that float over the player for everyone in the room.
- **Media library (file manager).** Folders, resumable chunked uploads of any size,
  live updates, preview, rename/move/delete. Files are checked with ffprobe, made
  fast-start, MKVs with browser-friendly codecs are repackaged to MP4 automatically, and
  thumbnails are generated. Other codecs (HEVC, AC-3, …) can be converted to
  H.264/AAC on demand.
- **Server-side downloads.** Paste a link (YouTube and the
  [sites yt-dlp supports](https://github.com/yt-dlp/yt-dlp/blob/master/supportedsites.md))
  and the server saves the video into the library — now, at a scheduled time, or on hold
  until you start it. Video only, with a quality cap, live progress, cancel and retry.
- **Accounts, not guests.** In private mode there is no public sign-up: an admin creates users or invite links.
  Per-user permissions for creating rooms, uploading, downloading and managing the
  library.
- **Fast and light.** Rust (axum/tokio) server, SQLite, a SvelteKit SPA with
  precompressed, cache-forever assets; the player code loads only inside rooms.
- **Responsive UI** designed for 360 px phones first, dark and light themes, keyboard
  shortcuts, Media Session (lock-screen controls).

## What the seller gets

- **A landing page** with your name, your texts and your plans, a sign-up form, and a
  demo room visitors can try before buying.
- **Plans you define**: price, currency and period; storage (or streaming only); people
  per room; number of rooms; and whether downloads, calls and public links are included.
  Free plans are plans with price 0.
- **Three ways to be paid**: Stripe Checkout (optional), manual payments you confirm under
  Admin → Orders, and voucher codes you can sell anywhere. Every purchase buys one period;
  nothing renews by itself.
- **Limits that hold**: a private library per customer with a storage quota, seats per
  room, a room limit; rooms pause when a plan ends and come back when it is renewed.
- **Public room links**: a customer's friends join without an account, as guests.
- **Admin**: a setup checklist, orders, codes, revenue per currency, users with their plan
  and storage, site texts, terms and privacy pages.

Setting up the shop is described step by step in
[examples/production](examples/production/README.md).

`SAMEFRAME_MODE=private` makes this build behave like the self-hosted edition (accounts by
invite, one shared library, no plans); it exists mainly for tests. For a private server
use the [self-hosted edition](https://github.com/m2hs4n/Sameframe/tree/main).

## Quick start

Requires Docker with Compose v2.

```sh
git clone -b production https://github.com/m2hs4n/Sameframe.git sameframe && cd sameframe
docker compose up -d
docker compose logs sameframe | grep -A3 "first admin"
```

Open <http://localhost:8080>: you see the landing page. Sign in as **admin** with the
password printed in the log (it is shown only once; change it under *Profile*) and follow
the checklist under **Admin → Overview**. The first `up` builds the image, which takes a
few minutes.

To change settings: `cp .env.example .env`, edit, `docker compose up -d`. To sell for
real you need a domain with HTTPS: use the [production example](examples/production/README.md),
which adds Caddy with automatic certificates.

## A short tour

- **Rooms** — Create a room, choose whether members may control playback, edit the queue
  and chat, and copy its link. Paste any link into the bar under the player: *Play now*
  or *Add to queue*. The sync pill at the top shows "In sync · 38 ms".
- **Permissions** — In the room's *People* tab, click a person's control / queue / chat
  icons to allow or forbid them individually; kick, ban, make moderator from the `⋯`
  menu. *Settings* holds the room defaults, lock, and delete.
- **Library** — Upload (or drag and drop) videos and music; they are processed in a few
  seconds and can be played in any room via *Library* or *Watch in room…*.
- **Downloads** — Paste a link, pick a folder, quality and *Now / Later / Hold*; the
  server fetches it with yt-dlp and adds it to the library.
- **Admin** — Users and their permissions, invite links, and a system page with disk
  usage and the ffmpeg / yt-dlp versions.

The [user guide](docs/USER_GUIDE.md) covers everything in detail, including keyboard
shortcuts.

## Configuration

Environment variables, all optional. The most important ones:

| Variable | Default | Purpose |
|---|---|---|
| `SAMEFRAME_PUBLIC_URL` | *(unset)* | The URL users open, e.g. `https://watch.example.com`. Set it behind a reverse proxy; enables `Secure` cookies. |
| `SAMEFRAME_TRUST_PROXY` | `false` | Trust `X-Forwarded-For` / `X-Forwarded-Host` from your proxy. |
| `SAMEFRAME_ADMIN_USERNAME` | `admin` | First admin account (created only if no admin exists). |
| `SAMEFRAME_ADMIN_PASSWORD` | *(generated, logged once)* | Its password. |
| `SAMEFRAME_PASSWORD_MIN_LENGTH` | `8` | Shortest password accepted anywhere (private mode: `1` = any non-empty password). |
| `SAMEFRAME_MAX_UPLOAD_MB` | `20480` | Max size of one upload. |
| `SAMEFRAME_MAX_DOWNLOAD_MB` | `20480` | Max size of one server-side download. |
| `SAMEFRAME_DOWNLOAD_CONCURRENCY` | `2` | Parallel downloads. |
| `SAMEFRAME_PROCESS_CONCURRENCY` | `1` | Parallel ffmpeg jobs. |
| `SAMEFRAME_ALLOW_PRIVATE_DOWNLOADS` | `false` | Allow downloads from LAN / loopback addresses. |
| `SAMEFRAME_TURN_URLS` / `SAMEFRAME_TURN_SECRET` | *(unset)* | TURN relay for calls between people who cannot connect directly (see [examples/turn](examples/turn/README.md)). |
| `SAMEFRAME_CALL_MAX` | `8` | Most people in one room's voice/video call (2–16). |
| `SAMEFRAME_YTDLP_AUTO_UPDATE` | `false` | Fetch the newest yt-dlp at every container start. |
| `SAMEFRAME_PORT` | `8080` | Host port in `compose.yaml`. |

Full reference, including yt-dlp cookies and proxy settings:
[docs/CONFIGURATION.md](docs/CONFIGURATION.md). Every variable is also listed in
[.env.example](.env.example).

## Reverse proxy

Behind a proxy, set `SAMEFRAME_PUBLIC_URL` and `SAMEFRAME_TRUST_PROXY=true`. The proxy must
forward WebSockets (`/api/rooms/<id>/ws`), not buffer Server-Sent Events
(`/api/events`), accept request bodies of 64 MiB (upload chunks), and pass `Host` and
`Origin` unchanged. Ready-made setups:

- [Caddy](examples/caddy/README.md) — automatic HTTPS, zero proxy tuning
- [Traefik](examples/traefik/README.md) — Docker labels
- [nginx](examples/nginx/README.md) — complete server block
- [Host directory for data](examples/bind-mount/README.md) — bind mount with the right ownership
- [TURN relay](examples/turn/README.md) — coturn next to Sameframe for calls across difficult networks

Details: [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md#reverse-proxy-and-https).

## Updating

```sh
git pull && docker compose up -d --build
```

Database migrations run automatically. Rooms reconnect by themselves. yt-dlp ages much
faster than Sameframe: rebuild with `docker compose build --no-cache`, or set
`SAMEFRAME_YTDLP_AUTO_UPDATE=true` and restart the container when downloads start failing.

## Backup and restore

Everything lives in the `/data` volume: `sameframe.db` (SQLite, WAL mode) plus the `media/`
and `thumbs/` directories. Either stop the container and copy the volume, or snapshot the
database while running with `sqlite3 sameframe.db ".backup backup.db"` and copy the media
directories. Do not copy `sameframe.db` alone while the server runs — the `-wal` file holds
recent writes. Step-by-step commands and restore:
[docs/DEPLOYMENT.md](docs/DEPLOYMENT.md#backup-and-restore).

## FAQ and troubleshooting

**"The owner of this video doesn't allow embedding."**
The YouTube uploader disabled embedding on other sites; no embed-based app can play it.
Use *Download to library* (needs the Download permission) and play it from the library.

**Downloads fail ("Sign in to confirm you're not a bot", "HTTP Error 403", "Unsupported
URL").**
Sites change constantly and YouTube is suspicious of server IPs. First update yt-dlp
(`SAMEFRAME_YTDLP_AUTO_UPDATE=true`, optionally `SAMEFRAME_YTDLP_CHANNEL=nightly`, then
restart). If YouTube still refuses, give yt-dlp cookies from a signed-in browser or a
proxy via its config file — see
[CONFIGURATION.md](docs/CONFIGURATION.md#yt-dlp-configuration-cookies-proxy). Check the
version on *Admin → System*.

**A file is marked "Needs conversion" / "This media can't be played in your browser".**
Browsers play H.264/AV1/VP9 video with AAC/MP3/Opus audio. HEVC (H.265), AC-3, DTS and
similar need a conversion: use *Convert* in the file's menu (CPU-heavy, so never
automatic). MKV files with compatible codecs are repackaged automatically.

**The video starts muted / shows "Tap to unmute".**
Browsers block autoplay with sound until you interact with the page. One tap unmutes it
for the session.

**A direct link does not play, but opens fine in a new tab.**
If Sameframe is served over `https://`, browsers block `http://` media as mixed content.
Use an `https://` link, or download the file to the library. Also, many "video pages" are
web pages, not media files — Sameframe warns about those when you paste them.

**Signing in fails with "Cross-origin request refused."**
The `Origin` the browser sends does not match the server. Set `SAMEFRAME_PUBLIC_URL` to the
exact URL you open (scheme, host and port), and make sure your proxy passes `Host`
unchanged. Changing `SAMEFRAME_PUBLIC_URL` to `https://…` also requires actually serving
HTTPS (cookies become `Secure`).

**Viewers drift apart or keep jumping.**
Check the sync pill: high latency or "Syncing…" points to a slow connection to the media
source (not to Sameframe). For library files the server's upload bandwidth is shared by
all viewers; lower the quality or convert large files. Viewers on very slow connections
are given a larger tolerance automatically so they are not stuck seeking.

**The camera/microphone button says calls need HTTPS.**
Browsers only allow the camera and microphone on `https://` pages or `http://localhost`.
A plain-http LAN address cannot use calls; put Sameframe behind HTTPS (the
[Caddy example](examples/caddy/README.md) is the quickest). See
[DEPLOYMENT.md → Voice and video calls](docs/DEPLOYMENT.md#voice-and-video-calls).

**A call connects for some people but not others.**
Some pairs cannot connect directly — typically someone on mobile data, behind a strict
NAT or on a corporate network ("works on Wi-Fi, not on 4G"). They need a TURN relay: run
the [TURN example](examples/turn/README.md) and set `SAMEFRAME_TURN_URLS` /
`SAMEFRAME_TURN_SECRET`. If relayed calls connect but stay silent or one-way, the relay's
UDP port range is blocked or not published.

**I lost the admin password.**
Another admin can reset it on the Admin page. If you were the only admin, follow
[DEPLOYMENT.md → Lost admin password](docs/DEPLOYMENT.md#lost-admin-password): it creates a
temporary rescue admin without touching anything else.

**Can I import my existing media folder?**
Not yet: the library only contains files uploaded through the UI (resumable, any size)
or downloaded by the server. Files placed in the data directory by hand are ignored.

## Documentation

| Document | For |
|---|---|
| [User guide](docs/USER_GUIDE.md) | admins and room owners: accounts, invites, permissions, rooms, library, downloads, shortcuts |
| [Configuration](docs/CONFIGURATION.md) | every environment variable and build argument, yt-dlp cookies/proxy |
| [Deployment](docs/DEPLOYMENT.md) | Docker, reverse proxies, HTTPS, calls and TURN, systemd, storage, backup, upgrades, security checklist |
| [Development](docs/DEVELOPMENT.md) | running from source, tests, conventions, adding a player adapter |
| [Architecture](docs/ARCHITECTURE.md) | how it works: sync design, permissions, media pipeline, data model |
| [Protocol](docs/PROTOCOL.md) | the REST, SSE and WebSocket contract between server and web app |
| [Design](docs/DESIGN.md) | the UI specification |
| [Production edition](docs/PRODUCTION.md) | the specification of production mode: plans, orders, quotas, guests, its API and UI |
| [Examples](examples/) | Caddy, Traefik, nginx, bind mount, TURN relay, [selling access (production mode)](examples/production/README.md) |

## Tech stack

- **Server**: Rust, tokio, axum (REST, WebSocket, SSE), sqlx + SQLite (WAL), mimalloc.
- **Web**: SvelteKit (static SPA, Svelte 5 runes), TypeScript, Tailwind CSS v4, bits-ui,
  Lucide icons, hls.js (loaded on demand), the YouTube IFrame API.
- **Media**: ffmpeg / ffprobe, yt-dlp with deno.
- **Packaging**: one multi-stage Docker image (Debian slim, non-root, multi-arch), Compose.

## Project layout

```
server/      Rust server (API, realtime rooms, media pipeline, downloads, SPA serving)
web/         SvelteKit single-page app
docker/      container entrypoint, health check, yt-dlp fetcher
docs/        architecture, protocol, design and the guides above
examples/    reverse-proxy, bind-mount and TURN setups
Dockerfile   compose.yaml   .env.example   Makefile
```

## Development

Needs Rust ≥ 1.88, Node.js ≥ 22.12 and ffmpeg.

```sh
make dev     # server on :8080 + Vite on :5173 (proxying /api), Ctrl-C stops both
make test    # cargo test + vitest
make lint    # rustfmt, clippy -D warnings, prettier, eslint, svelte-check
```

Open <http://localhost:5173> and sign in as `admin` / `sameframe-dev`. More in
[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Roadmap

Ideas, roughly in order of interest — contributions welcome:

- More player adapters: Vimeo, Twitch, SoundCloud.
- A "wait for everyone" mode that pauses the room while any viewer is buffering.
- Password reset and e-mail verification by mail (SMTP) for production mode.
- Recurring billing; more payment providers.
- Importing an existing media directory into the library.
- Larger calls via an SFU (a media server that forwards each camera once), beyond the
  peer-to-peer mesh.

Not planned for v1 (see [ARCHITECTURE.md](docs/ARCHITECTURE.md#1-goals-and-non-goals)):
screen sharing, re-streaming third-party video through the server,
and running several server instances against one data directory.

## Contributing

Issues and pull requests are welcome; please read [CONTRIBUTING.md](CONTRIBUTING.md)
first. Security problems: see [SECURITY.md](SECURITY.md) (private advisory, not a public
issue).

## License

[MIT](LICENSE) © 2026 Mohsen
