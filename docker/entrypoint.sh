#!/bin/sh
# Sameframe container entrypoint (runs under tini).
#
# 1. When started as root (`user: "0:0"`), fixes the ownership of /data for PUID/PGID and
#    drops privileges. The default image user is already non-root, so this path is opt-in.
# 2. Checks that the data directory is writable and explains how to fix it if not.
# 3. With SAMEFRAME_YTDLP_AUTO_UPDATE=true, fetches the latest yt-dlp into /data/bin before
#    starting (fail-soft: on any problem the bundled or previously fetched copy is used).
set -eu

DATA_DIR="${SAMEFRAME_DATA_DIR:-/data}"

log() { printf 'sameframe-entrypoint: %s\n' "$*" >&2; }

# --- 1. optional privilege drop ------------------------------------------------------------
if [ "$(id -u)" = "0" ]; then
	PUID="${PUID:-1000}"
	PGID="${PGID:-1000}"
	mkdir -p "$DATA_DIR"
	if [ "$(stat -c %u:%g "$DATA_DIR")" != "$PUID:$PGID" ]; then
		log "changing ownership of $DATA_DIR to $PUID:$PGID (one-time, may take a moment)"
		chown -R "$PUID:$PGID" "$DATA_DIR"
	fi
	exec setpriv --reuid="$PUID" --regid="$PGID" --clear-groups -- "$0" "$@"
fi

# --- 2. data directory -----------------------------------------------------------------------
mkdir -p "$DATA_DIR" 2>/dev/null || true
if ! touch "$DATA_DIR/.write-test" 2>/dev/null; then
	log "ERROR: $DATA_DIR is not writable by uid $(id -u) gid $(id -g)."
	log "  For a host directory run:  sudo chown -R $(id -u):$(id -g) <host dir>"
	log "  or run the container with  user: \"<uid>:<gid>\"  matching the directory owner."
	exit 1
fi
rm -f "$DATA_DIR/.write-test"
mkdir -p "${XDG_CACHE_HOME:-$DATA_DIR/cache}" "${XDG_CONFIG_HOME:-$DATA_DIR/config}" 2>/dev/null || true

# --- 3. yt-dlp self-update -------------------------------------------------------------------
case "${SAMEFRAME_YTDLP_AUTO_UPDATE:-false}" in
true | 1 | yes | on)
	if [ -z "${SAMEFRAME_YTDLP_BIN:-}" ]; then
		bin_dir="$DATA_DIR/bin"
		if python3 /usr/local/lib/sameframe/fetch-ytdlp.py \
			--channel "${SAMEFRAME_YTDLP_CHANNEL:-stable}" \
			--timeout "${SAMEFRAME_YTDLP_UPDATE_TIMEOUT:-30}" \
			--dest "$bin_dir/yt-dlp"; then
			:
		else
			log "yt-dlp update failed; continuing"
		fi
		if [ -x "$bin_dir/yt-dlp" ] && "$bin_dir/yt-dlp" --version >/dev/null 2>&1; then
			export SAMEFRAME_YTDLP_BIN="$bin_dir/yt-dlp"
			log "using yt-dlp $("$bin_dir/yt-dlp" --version) from $bin_dir"
		else
			log "using bundled yt-dlp $(yt-dlp --version 2>/dev/null || echo '?')"
		fi
	else
		log "SAMEFRAME_YTDLP_BIN is set; skipping yt-dlp auto-update"
	fi
	;;
esac

exec "$@"
