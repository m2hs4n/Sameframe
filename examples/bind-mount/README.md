# Sameframe with a host directory for data

Use this when you want the database and the media library in a normal directory on the
host (backups with `rsync`, a big disk, a NAS mount) instead of a Docker named volume.

```sh
# from this directory
mkdir -p data
printf 'SAMEFRAME_UID=%s\nSAMEFRAME_GID=%s\n' "$(id -u)" "$(id -g)" > .env
docker compose up -d
docker compose logs sameframe | grep -A3 "first admin"
```

## Ownership

The container never runs as root by default. The process must be able to write the whole
data directory, so the directory owner and the container user must match. Pick one:

1. **Run as your user** (recommended): set `SAMEFRAME_UID` / `SAMEFRAME_GID` as above; the
   compose file passes them to `user:`. Nothing needs `chown`.
2. **Keep the image default** (uid/gid 1000): `sudo chown -R 1000:1000 data`.
3. **PUID/PGID style**: start the container as root and let the entrypoint fix ownership
   once and drop privileges:

   ```yaml
   user: "0:0"
   environment:
     PUID: "1001"
     PGID: "1001"
   ```

   The entrypoint runs `chown -R` only when the top-level directory has a different
   owner, then runs the server as `PUID:PGID` (via `setpriv`), never as root.

If the directory is not writable the container exits immediately with a message that
names the uid/gid it runs as.

## Layout

```
data/
├── sameframe.db (+ -wal, -shm)   SQLite database
├── media/                       library files, stored under generated names
├── thumbs/                      WebP thumbnails
├── tmp/                         uploads and downloads in progress
├── cache/                       yt-dlp and deno caches
├── config/                      optional yt-dlp config (config/yt-dlp/config)
└── bin/                         yt-dlp fetched by SAMEFRAME_YTDLP_AUTO_UPDATE
```

Everything must live on **one filesystem**: do not mount `media/` from a different disk
than `tmp/`, because finished files are moved into the library with a rename. To put the
library on another disk, move the whole data directory there (`SAMEFRAME_DATA_PATH`).

Files are stored under generated ids, not their display names, so the `media/` directory
is not meant to be browsed or filled by hand. Sameframe cannot import existing files from a
directory; upload them through the web UI (resumable, any size up to
`SAMEFRAME_MAX_UPLOAD_MB`).
