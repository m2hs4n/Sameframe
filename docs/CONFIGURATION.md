# Configuration reference

Matinee is configured only through environment variables. Nothing is required: with no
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

Read by the `matinee-server` binary (`server/src/config.rs`).

| Variable | Default (binary) | Default (image) | Meaning |
|---|---|---|---|
| `MATINEE_BIND` | `0.0.0.0:8080` | same | Listen address, `host:port`. IPv6: `[::]:8080`. |
| `MATINEE_DATA_DIR` | `./data` | `/data` | Database, library, thumbnails, temp files. See [storage layout](DEPLOYMENT.md#storage-layout). |
| `MATINEE_STATIC_DIR` | `./public` | `/app/public` | The built web app (`web/build`). If it has no `index.html` the server logs a warning and serves the API only. |
| `MATINEE_PUBLIC_URL` | *(unset)* | *(unset)* | The URL users open, e.g. `https://watch.example.com`. Only the origin is used (path ignored). See below. |
| `MATINEE_TRUST_PROXY` | `false` | `false` | Trust `X-Forwarded-For` (client IP for login rate limiting) and `X-Forwarded-Host` (origin check). Enable only behind a reverse proxy that sets them. |
| `MATINEE_ADMIN_USERNAME` | `admin` | `admin` | Username of the first admin, created when **no admin exists**. 3–32 chars `[a-zA-Z0-9_.-]`. |
| `MATINEE_ADMIN_PASSWORD` | *(generated)* | *(generated)* | Password for that first admin (8–200 chars). If unset, a random 20-character password is generated and printed **once** in the log. Ignored once an admin exists. |
| `MATINEE_SESSION_DAYS` | `30` | `30` | Session lifetime in days (sliding; clamped to 1–3650). |
| `MATINEE_MAX_UPLOAD_MB` | `20480` | `20480` | Maximum size of one uploaded file, MiB. Uploads are also refused when the disk lacks the space. |
| `MATINEE_MAX_DOWNLOAD_MB` | `20480` | `20480` | Maximum size of one server-side download, MiB (passed to yt-dlp as `--max-filesize`). |
| `MATINEE_MIN_FREE_MB` | *(auto)* | *(auto)* | Free disk space always kept in reserve, MiB. Uploads and downloads are refused or stopped below it. Default: 1024 or 1 % of the disk, whichever is smaller. |
| `MATINEE_DOWNLOAD_CONCURRENCY` | `2` | `2` | Download jobs running at the same time (minimum 1). |
| `MATINEE_PROCESS_CONCURRENCY` | `1` | `1` | ffmpeg jobs (probe, remux, fast-start, thumbnails, conversions) at the same time (minimum 1). Raise it on machines with many cores if conversions queue up. |
| `MATINEE_ALLOW_PRIVATE_DOWNLOADS` | `false` | `false` | Allow server-side downloads from hosts that resolve to loopback, private or link-local addresses. Off by default so users cannot make the server fetch from your internal network. |
| `MATINEE_LOG` | `info` | `info` | Log filter: `error`, `warn`, `info`, `debug`, `trace`, or a [tracing filter](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html) such as `info,matinee_server=debug`. |
| `MATINEE_FFMPEG_BIN` | `ffmpeg` | `ffmpeg` | ffmpeg executable: a name looked up on `PATH` or a path. |
| `MATINEE_FFPROBE_BIN` | `ffprobe` | `ffprobe` | ffprobe executable. |
| `MATINEE_YTDLP_BIN` | `yt-dlp` | `yt-dlp` | yt-dlp executable. Set automatically by the image's auto-update (below). |

### `MATINEE_PUBLIC_URL` in detail

Every state-changing request and every WebSocket upgrade must carry an `Origin` header
(CSRF protection).

- **Unset**: the origin's `host[:port]` must equal the request's `Host` header (or
  `X-Forwarded-Host` with `MATINEE_TRUST_PROXY=true`). This works for `http://localhost`,
  LAN IPs and most proxies without configuration.
- **Set**: the origin must equal it exactly (`https://watch.example.com`). If the URL is
  `https://…`, session cookies get the `Secure` flag, so the site **must** then be served
  over HTTPS.

Set it whenever Matinee runs behind a reverse proxy with its own domain. If sign-in fails
with "Cross-origin request refused.", this variable (or the proxy's `Host` handling) is
the cause.

Examples:

```sh
MATINEE_PUBLIC_URL=https://watch.example.com   # behind an HTTPS reverse proxy
MATINEE_PUBLIC_URL=http://192.168.1.20:8080      # fixed LAN address, plain http
```

## Container image variables

Handled by the image's entrypoint (`docker/entrypoint.sh`), not by the server binary.

| Variable | Default | Meaning |
|---|---|---|
| `MATINEE_YTDLP_AUTO_UPDATE` | `false` | On every container start, download the newest yt-dlp (verified against the release's SHA-256 sums) to `/data/bin/yt-dlp` and use it. Fail-soft: if GitHub is unreachable the previously fetched or the bundled copy is used. Recommended if you download from YouTube, which breaks old yt-dlp versions often. |
| `MATINEE_YTDLP_CHANNEL` | `stable` | `stable`, `nightly` or `master` — which yt-dlp release stream the auto-update follows. `nightly` usually gets site fixes days before a stable release. |
| `MATINEE_YTDLP_UPDATE_TIMEOUT` | `30` | Seconds allowed for each update request. |
| `PUID` / `PGID` | `1000` | Only when the container is started as root (`user: "0:0"`): the entrypoint `chown`s `/data` (once, if its owner differs) and runs the server as this uid/gid. See [examples/bind-mount](../examples/bind-mount/README.md). |
| `XDG_CONFIG_HOME` | `/data/config` | yt-dlp reads `$XDG_CONFIG_HOME/yt-dlp/config` (see below). |
| `XDG_CACHE_HOME` | `/data/cache` | yt-dlp cache. |
| `DENO_DIR` | `/data/cache/deno` | deno cache (used by yt-dlp for YouTube). |

Compose-only (used for interpolation in the provided compose files):

| Variable | Default | Meaning |
|---|---|---|
| `MATINEE_PORT` | `8080` | Host port published by `compose.yaml`. |
| `MATINEE_DOMAIN` | `watch.example.com` | Domain in the Caddy / Traefik / nginx examples. |
| `ACME_EMAIL` | — | Let's Encrypt account e-mail in the Traefik example. |
| `MATINEE_UID` / `MATINEE_GID` / `MATINEE_DATA_PATH` | `1000` / `1000` / `./data` | Bind-mount example. |

### Build arguments

`docker build --build-arg NAME=value .`

| Argument | Default | Meaning |
|---|---|---|
| `YTDLP_VERSION` | `latest` | yt-dlp release tag baked into the image, e.g. `2026.12.12`. |
| `DENO_VERSION` | `2.9.9` | deno version (from the official `denoland/deno:bin-*` image). |
| `NODE_VERSION` / `RUST_VERSION` / `DEBIAN_RELEASE` | `26` / `1.100` / `trixie` | Build toolchains and runtime base. |
| `UID` / `GID` | `1000` / `1000` | uid/gid of the built-in `matinee` user. |
| `BUILD_JOBS` | `2` | Parallel rustc jobs. The default keeps the release build (LTO) at a few GB of RAM; raise it on big machines (`--build-arg BUILD_JOBS=8`), or set it empty for one job per CPU. |
| `VERSION` / `REVISION` | `dev` / — | OCI labels. |

## yt-dlp configuration (cookies, proxy)

yt-dlp reads its normal configuration files, so extra options need no Matinee setting.
In the container the user config file is **`/data/config/yt-dlp/config`** (because
`XDG_CONFIG_HOME=/data/config`); `/etc/yt-dlp.conf` is read as well and can be mounted
read-only.

YouTube frequently answers server IP addresses with "Sign in to confirm you're not a bot".
Export cookies from a browser session (see the
[yt-dlp FAQ](https://github.com/yt-dlp/yt-dlp/wiki/FAQ#how-do-i-pass-cookies-to-yt-dlp))
and point yt-dlp at them:

```sh
# on the host, with the default named volume
docker compose cp cookies.txt matinee:/data/config/cookies.txt
docker compose exec matinee sh -c \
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
Matinee's own arguments; do not set them there.
