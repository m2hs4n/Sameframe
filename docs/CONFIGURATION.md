# Configuration reference

Sameframe is configured only through environment variables. Nothing is required: with no
configuration at all the container starts, creates an admin account and listens on port
8080.

- With Docker Compose, put variables in a `.env` file next to `compose.yaml` (start from
  [`.env.example`](../.env.example)); every variable in it is passed to the container.
- With `docker run`, use `-e NAME=value` or `--env-file .env`.
- On bare metal, export them in the service environment (see the systemd unit in
  [DEPLOYMENT.md](DEPLOYMENT.md#bare-metal-systemd)).

Values are trimmed; an **empty value means "use the default"**. Booleans accept
`true`/`false`, `1`/`0`, `yes`/`no`, `on`/`off`; anything else stops the server with an
error that names the variable. Numbers must be plain integers.

## Server variables

Read by the `sameframe-server` binary (`server/src/config.rs`).

| Variable | Default (binary) | Default (image) | Meaning |
|---|---|---|---|
| `SAMEFRAME_BIND` | `0.0.0.0:8080` | same | Listen address, `host:port`. IPv6: `[::]:8080`. |
| `SAMEFRAME_DATA_DIR` | `./data` | `/data` | Database, library, thumbnails, temp files. See [storage layout](DEPLOYMENT.md#storage-layout). |
| `SAMEFRAME_STATIC_DIR` | `./public` | `/app/public` | The built web app (`web/build`). If it has no `index.html` the server logs a warning and serves the API only. |
| `SAMEFRAME_PUBLIC_URL` | *(unset)* | *(unset)* | The URL users open, e.g. `https://watch.example.com`. Only the origin is used (path ignored). See below. |
| `SAMEFRAME_TRUST_PROXY` | `false` | `false` | Trust `X-Forwarded-For` (client IP for login rate limiting) and `X-Forwarded-Host` (origin check). Enable only behind a reverse proxy that sets them. |
| `SAMEFRAME_ADMIN_USERNAME` | `admin` | `admin` | Username of the first admin, created when **no admin exists**. 3–32 chars `[a-zA-Z0-9_.-]`. |
| `SAMEFRAME_ADMIN_PASSWORD` | *(generated)* | *(generated)* | Password for that first admin (length per `SAMEFRAME_PASSWORD_MIN_LENGTH`, at most 200 chars). If unset, a random 20-character password is generated and printed **once** in the log. Ignored once an admin exists. |
| `SAMEFRAME_PASSWORD_MIN_LENGTH` | `8` | `8` | Shortest password accepted anywhere a password is set (1–64). In private mode the default is `1`, which accepts any non-empty password; raise it there (for example to `10`) when the server is reachable from the internet. |
| `SAMEFRAME_SESSION_DAYS` | `30` | `30` | Session lifetime in days (sliding; clamped to 1–3650). |
| `SAMEFRAME_MAX_UPLOAD_MB` | `20480` | `20480` | Maximum size of one uploaded file, MiB. Uploads are also refused when the disk lacks the space. |
| `SAMEFRAME_MAX_DOWNLOAD_MB` | `20480` | `20480` | Maximum size of one server-side download, MiB (passed to yt-dlp as `--max-filesize`). |
| `SAMEFRAME_MIN_FREE_MB` | *(auto)* | *(auto)* | Free disk space always kept in reserve, MiB. Uploads and downloads are refused or stopped below it. Default: 1024 or 1 % of the disk, whichever is smaller. |
| `SAMEFRAME_DOWNLOAD_CONCURRENCY` | `2` | `2` | Download jobs running at the same time (minimum 1). |
| `SAMEFRAME_PROCESS_CONCURRENCY` | `1` | `1` | ffmpeg jobs (probe, remux, fast-start, thumbnails, conversions) at the same time (minimum 1). Raise it on machines with many cores if conversions queue up. |
| `SAMEFRAME_ALLOW_PRIVATE_DOWNLOADS` | `false` | `false` | Allow server-side downloads from hosts that resolve to loopback, private or link-local addresses. Off by default so users cannot make the server fetch from your internal network. |
| `SAMEFRAME_CALL_MAX` | `8` | `8` | People in one room's voice/video call. Clamped to 2–16. See [calls](#voice-and-video-calls). |
| `SAMEFRAME_ICE_SERVERS` | Google public STUN | same | JSON array of WebRTC ICE servers handed to call participants; `[]` for none. See [calls](#voice-and-video-calls). |
| `SAMEFRAME_TURN_URLS` | *(unset)* | *(unset)* | Comma-separated `turn:` / `turns:` URLs of a TURN relay that accepts short-lived credentials (coturn `use-auth-secret`). Needs `SAMEFRAME_TURN_SECRET`. |
| `SAMEFRAME_TURN_SECRET` | *(unset)* | *(unset)* | The relay's shared secret (coturn `static-auth-secret`). Needs `SAMEFRAME_TURN_URLS`. Used exactly as written (not trimmed). |
| `SAMEFRAME_MODE` | `production` | `production` | `production`: open sign-up, plans, orders, quotas and a landing page — see [production mode](#production-mode). `private`: invite-only, as described in most of these documents. Any other value stops the server. |
| `SAMEFRAME_STRIPE_SECRET_KEY` | *(unset)* | *(unset)* | Production mode: Stripe secret key (`sk_…`). Card payments are offered when this, the next variable and `SAMEFRAME_PUBLIC_URL` are all set. |
| `SAMEFRAME_STRIPE_WEBHOOK_SECRET` | *(unset)* | *(unset)* | Production mode: signing secret (`whsec_…`) of the Stripe webhook endpoint `{public URL}/api/billing/stripe/webhook`. |
| `SAMEFRAME_LOG` | `info` | `info` | Log filter: `error`, `warn`, `info`, `debug`, `trace`, or a [tracing filter](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html) such as `info,sameframe_server=debug`. |
| `SAMEFRAME_FFMPEG_BIN` | `ffmpeg` | `ffmpeg` | ffmpeg executable: a name looked up on `PATH` or a path. |
| `SAMEFRAME_FFPROBE_BIN` | `ffprobe` | `ffprobe` | ffprobe executable. |
| `SAMEFRAME_YTDLP_BIN` | `yt-dlp` | `yt-dlp` | yt-dlp executable. Set automatically by the image's auto-update (below). |

### `SAMEFRAME_PUBLIC_URL` in detail

Every state-changing request and every WebSocket upgrade must carry an `Origin` header
(CSRF protection).

- **Unset**: the origin's `host[:port]` must equal the request's `Host` header (or
  `X-Forwarded-Host` with `SAMEFRAME_TRUST_PROXY=true`). This works for `http://localhost`,
  LAN IPs and most proxies without configuration.
- **Set**: the origin must equal it exactly (`https://watch.example.com`). If the URL is
  `https://…`, session cookies get the `Secure` flag, so the site **must** then be served
  over HTTPS.

Set it whenever Sameframe runs behind a reverse proxy with its own domain. If sign-in fails
with "Cross-origin request refused.", this variable (or the proxy's `Host` handling) is
the cause.

Examples:

```sh
SAMEFRAME_PUBLIC_URL=https://watch.example.com   # behind an HTTPS reverse proxy
SAMEFRAME_PUBLIC_URL=http://192.168.1.20:8080      # fixed LAN address, plain http
```

### Production mode

`SAMEFRAME_MODE=production` is the default; nothing has to be set for it. Everything else about the shop — plans,
payment instructions, the demo, texts, terms — is set in the admin UI and stored in the
database. What differs from private mode:

- Sign-up is open (it can be closed again under Admin → Site), and accounts have an
  e-mail address.
- `SAMEFRAME_PASSWORD_MIN_LENGTH` defaults to `8` instead of `1`.
- `SAMEFRAME_PUBLIC_URL` should be set: links and payment return addresses are built from
  it, and Stripe is not offered without it. The server logs a warning at start when it is
  missing.
- `SAMEFRAME_MAX_UPLOAD_MB` and `SAMEFRAME_MAX_DOWNLOAD_MB` stay per-file caps; a
  subscriber's storage is limited by their plan on top of that.
- A database from private mode can be switched to production mode: accounts and rooms stay,
  the shared library becomes visible to admins only, and existing users need a plan (grant
  one under Admin → Users). Switching back is possible too; private mode ignores plans.

The walkthrough is [examples/production](../examples/production/README.md).

### Voice and video calls

Calls are peer-to-peer WebRTC: the server relays only the small signalling messages and
hands every participant a list of ICE servers when they join a call. Those servers help
two browsers find a path to each other; the media never passes through Sameframe. What to
put where, and when a relay is needed, is explained in
[DEPLOYMENT.md → Voice and video calls](DEPLOYMENT.md#voice-and-video-calls).

**`SAMEFRAME_CALL_MAX`** (default `8`) — the most people in one room's call. Values outside
2–16 are clamped; a non-number stops the server. Each participant sends their camera
separately to every other participant, so keep it small.

**`SAMEFRAME_ICE_SERVERS`** — a JSON array of
`{"urls": string | string[], "username"?: string, "credential"?: string}`, exactly the
browser's `RTCIceServer` format. Every URL must start with `stun:`, `stuns:`, `turn:` or
`turns:`. When unset, the list is one public STUN server run by Google,
`stun:stun.l.google.com:19302`. A STUN server only tells each browser its own public
address; Google's server thereby learns the participants' IP addresses, nothing else
(no media, no names, no room). To avoid it, point the variable at your own STUN server
(coturn answers STUN too) or set `[]`.

```sh
# Your own STUN server instead of Google's
SAMEFRAME_ICE_SERVERS='[{"urls":"stun:turn.example.com:3478"}]'

# STUN plus a TURN relay with a fixed username and password
SAMEFRAME_ICE_SERVERS='[{"urls":"stun:turn.example.com:3478"},{"urls":["turn:turn.example.com:3478?transport=udp","turn:turn.example.com:3478?transport=tcp"],"username":"sameframe","credential":"long-random-password"}]'

# No STUN at all: only people on the same network (or with public addresses) connect
SAMEFRAME_ICE_SERVERS=[]
```

Single quotes keep the JSON intact in a `.env` file (and in a shell). The list is sent
as-is to everyone who joins a call, so a fixed TURN password in it is visible to every
participant; prefer the pair below, which hands out credentials that expire.

**`SAMEFRAME_TURN_URLS` + `SAMEFRAME_TURN_SECRET`** — a TURN relay with a shared secret
(coturn's `use-auth-secret` / "TURN REST API" scheme). Each time someone joins a call,
Sameframe appends one entry to the list above with all the URLs and fresh credentials:

- `username` = `<unix expiry time>:<user id>`, expiring **12 hours** later;
- `credential` = `base64(HMAC-SHA1(secret, username))`.

The relay must be configured with the same secret (`use-auth-secret` and
`static-auth-secret=…` in coturn). A ready-made setup is in
[examples/turn](../examples/turn/README.md).

```sh
SAMEFRAME_TURN_URLS=turn:turn.example.com:3478?transport=udp,turn:turn.example.com:3478?transport=tcp,turns:turn.example.com:5349?transport=tcp
SAMEFRAME_TURN_SECRET=0f3c…   # from `openssl rand -hex 32`; the same value as coturn's static-auth-secret
```

The two variables combine with `SAMEFRAME_ICE_SERVERS` (left unset, Google's STUN server
stays in the list). Use a long random secret and never reuse the admin password: anyone
who knows it can use the relay.

The server refuses to start, with a message naming the variable, when:

- `SAMEFRAME_CALL_MAX` is not a number;
- `SAMEFRAME_ICE_SERVERS` is not a JSON array of such objects (an unknown key such as
  `"url"` counts), an entry has no URL, or a URL does not start with `stun:`, `stuns:`,
  `turn:` or `turns:` (`SAMEFRAME_ICE_SERVERS=stun:…` without the JSON is an error);
- an entry of `SAMEFRAME_ICE_SERVERS` has a `turn:` or `turns:` URL but no `username` and
  `credential` (browsers reject such an entry, which would break every call);
- only one of `SAMEFRAME_TURN_URLS` / `SAMEFRAME_TURN_SECRET` is set;
- `SAMEFRAME_TURN_URLS` lists no URL, or one that does not start with `turn:` or `turns:`.

## Container image variables

Handled by the image's entrypoint (`docker/entrypoint.sh`), not by the server binary.

| Variable | Default | Meaning |
|---|---|---|
| `SAMEFRAME_YTDLP_AUTO_UPDATE` | `false` | On every container start, download the newest yt-dlp (verified against the release's SHA-256 sums) to `/data/bin/yt-dlp` and use it. Fail-soft: if GitHub is unreachable the previously fetched or the bundled copy is used. Recommended if you download from YouTube, which breaks old yt-dlp versions often. |
| `SAMEFRAME_YTDLP_CHANNEL` | `stable` | `stable`, `nightly` or `master` — which yt-dlp release stream the auto-update follows. `nightly` usually gets site fixes days before a stable release. |
| `SAMEFRAME_YTDLP_UPDATE_TIMEOUT` | `30` | Seconds allowed for each update request. |
| `PUID` / `PGID` | `1000` | Only when the container is started as root (`user: "0:0"`): the entrypoint `chown`s `/data` (once, if its owner differs) and runs the server as this uid/gid. See [examples/bind-mount](../examples/bind-mount/README.md). |
| `XDG_CONFIG_HOME` | `/data/config` | yt-dlp reads `$XDG_CONFIG_HOME/yt-dlp/config` (see below). |
| `XDG_CACHE_HOME` | `/data/cache` | yt-dlp cache. |
| `DENO_DIR` | `/data/cache/deno` | deno cache (used by yt-dlp for YouTube). |

Compose-only (used for interpolation in the provided compose files):

| Variable | Default | Meaning |
|---|---|---|
| `SAMEFRAME_PORT` | `8080` | Host port published by `compose.yaml`. |
| `SAMEFRAME_DOMAIN` | `watch.example.com` | Domain in the Caddy / Traefik / nginx / TURN examples. |
| `TURN_SECRET` / `TURN_EXTERNAL_IP` | — (required) | Shared secret and public IPv4 of the host in the [TURN example](../examples/turn/README.md). |
| `ACME_EMAIL` | — | Let's Encrypt account e-mail in the Traefik example. |
| `SAMEFRAME_UID` / `SAMEFRAME_GID` / `SAMEFRAME_DATA_PATH` | `1000` / `1000` / `./data` | Bind-mount example. |

### Build arguments

`docker build --build-arg NAME=value .`

| Argument | Default | Meaning |
|---|---|---|
| `YTDLP_VERSION` | `latest` | yt-dlp release tag baked into the image, e.g. `2026.12.12`. |
| `DENO_VERSION` | `2.9.9` | deno version (from the official `denoland/deno:bin-*` image). |
| `NODE_VERSION` / `RUST_VERSION` / `DEBIAN_RELEASE` | `26` / `1.100` / `trixie` | Build toolchains and runtime base. |
| `UID` / `GID` | `1000` / `1000` | uid/gid of the built-in `sameframe` user. |
| `BUILD_JOBS` | `2` | Parallel rustc jobs. The default keeps the release build (LTO) at a few GB of RAM; raise it on big machines (`--build-arg BUILD_JOBS=8`), or set it empty for one job per CPU. |
| `VERSION` / `REVISION` | `dev` / — | OCI labels. |

## yt-dlp configuration (cookies, proxy)

yt-dlp reads its normal configuration files, so extra options need no Sameframe setting.
In the container the user config file is **`/data/config/yt-dlp/config`** (because
`XDG_CONFIG_HOME=/data/config`); `/etc/yt-dlp.conf` is read as well and can be mounted
read-only.

YouTube frequently answers server IP addresses with "Sign in to confirm you're not a bot".
Export cookies from a browser session (see the
[yt-dlp FAQ](https://github.com/yt-dlp/yt-dlp/wiki/FAQ#how-do-i-pass-cookies-to-yt-dlp))
and point yt-dlp at them:

```sh
# on the host, with the default named volume
docker compose cp cookies.txt sameframe:/data/config/cookies.txt
docker compose exec sameframe sh -c \
  'mkdir -p /data/config/yt-dlp && printf -- "--cookies /data/config/cookies.txt\n" > /data/config/yt-dlp/config'
```

Other useful lines for that file:

```
--proxy socks5://192.168.1.2:1080
--force-ipv4
--limit-rate 20M
```

yt-dlp rewrites the cookie file after use, so it must stay writable by the container user.
Options that change the output (`-o`, `-f`, `--merge-output-format`) are overridden by
Sameframe's own arguments; do not set them there.
