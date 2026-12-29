# Sameframe

Self-hosted, account-based "watch together" server. Create a room, send the link, and
watch YouTube videos, direct video/audio links or files from your own server library in
tight sync with friends — on phones and desktops.

Sameframe is for people who want a watch-party tool they run themselves, with the room
owner firmly in control and nothing to configure. It is one small container with one data volume: no
external database, no third party in the middle. Every viewer streams
the media directly at their own best quality; the server only keeps everyone's playback
position in step.

<!-- screenshots -->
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
- **Accounts, not guests.** No public sign-up: an admin creates users or invite links.
  Per-user permissions for creating rooms, uploading, downloading and managing the
  library.
- **Fast and light.** Rust (axum/tokio) server, SQLite, a SvelteKit SPA with
  precompressed, cache-forever assets; the player code loads only inside rooms.
- **Responsive UI** designed for 360 px phones first, dark and light themes, keyboard
  shortcuts, Media Session (lock-screen controls).

## Two ways to run it

| | **Private** (default) | **Hosted** (`SAMEFRAME_MODE=hosted`) |
|---|---|---|
| For | you and your friends | selling access to the public |
| Accounts | created by the admin or by invite | anyone can sign up |
| What an account may do | flags the admin sets per user | the plan it bought |
| Library | one, shared by everyone | private, one per user, with a storage limit per plan |
| Extras | – | landing page, plans you define, orders, voucher codes, optional Stripe, a demo room |

Same code, same image; the mode is one environment variable. Selling with it is described
in the [hosted example](examples/hosted/README.md). Both modes have **public room links**:
the owner switches one on and friends join without an account (in private mode the admin
allows it first under Admin → Site).

## Quick start

Requires Docker with Compose v2.

```sh
git clone <this repository> sameframe && cd sameframe
docker compose up -d
docker compose logs sameframe | grep -A3 "first admin"
```

Open <http://localhost:8080> and sign in as **admin** with the password printed in the
log (it is shown only once; change it under *Profile*). The first `up` builds the image,
which takes a few minutes.

To change settings: `cp .env.example .env`, edit, `docker compose up -d`. For a real
domain with HTTPS use the [Caddy example](examples/caddy/README.md) — it is two more
commands.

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
| `SAMEFRAME_PASSWORD_MIN_LENGTH` | `1` | Shortest password accepted anywhere (1 = any non-empty password). |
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
| [Hosted edition](docs/HOSTED.md) | the specification of hosted mode: plans, orders, quotas, guests, its API and UI |
| [Examples](examples/) | Caddy, Traefik, nginx, bind mount, TURN relay, [selling access (hosted mode)](examples/hosted/README.md) |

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
- Password reset and e-mail verification by mail (SMTP) for hosted mode.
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
