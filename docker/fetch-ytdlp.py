"""Downloads the yt-dlp zipapp and verifies it against the release's SHA2-256SUMS.

Used at image build time (pinned or latest release) and, with SAMEFRAME_YTDLP_AUTO_UPDATE,
at container start. Only the standard library is used so the image needs no curl.

    python3 fetch-ytdlp.py --dest /usr/local/bin/yt-dlp [--version 2026.12.12 | --channel nightly]
"""

import argparse
import hashlib
import os
import sys
import tempfile
import urllib.request

REPOS = {
    "stable": "yt-dlp/yt-dlp",
    "nightly": "yt-dlp/yt-dlp-nightly-builds",
    "master": "yt-dlp/yt-dlp-master-builds",
}
ASSET = "yt-dlp"


def fetch(url: str, timeout: float) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": "sameframe-ytdlp-fetch"})
    with urllib.request.urlopen(req, timeout=timeout) as res:
        return res.read()


def main() -> int:
    p = argparse.ArgumentParser()
    p.add_argument("--dest", required=True)
    p.add_argument("--version", default="latest", help="release tag or 'latest'")
    p.add_argument("--channel", default="stable", choices=sorted(REPOS))
    p.add_argument("--timeout", type=float, default=60)
    a = p.parse_args()

    repo = REPOS[a.channel]
    if a.version in ("", "latest"):
        base = f"https://github.com/{repo}/releases/latest/download"
    else:
        base = f"https://github.com/{repo}/releases/download/{a.version}"

    try:
        sums = fetch(f"{base}/SHA2-256SUMS", a.timeout).decode()
        expected = next(
            (line.split()[0] for line in sums.splitlines() if line.split()[-1:] == [ASSET]),
            None,
        )
        if expected is None:
            raise RuntimeError("no checksum for the yt-dlp zipapp in SHA2-256SUMS")

        dest = os.path.abspath(a.dest)
        if os.path.exists(dest):
            with open(dest, "rb") as f:
                if hashlib.sha256(f.read()).hexdigest() == expected:
                    print(f"yt-dlp at {dest} is already current", file=sys.stderr)
                    return 0

        data = fetch(f"{base}/{ASSET}", a.timeout)
        actual = hashlib.sha256(data).hexdigest()
        if actual != expected:
            raise RuntimeError(f"checksum mismatch: expected {expected}, got {actual}")

        os.makedirs(os.path.dirname(dest), exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=os.path.dirname(dest), prefix=".yt-dlp.")
        with os.fdopen(fd, "wb") as f:
            f.write(data)
        os.chmod(tmp, 0o755)
        os.replace(tmp, dest)  # atomic: a running download keeps the old inode
        print(f"installed yt-dlp from {base} to {dest}", file=sys.stderr)
        return 0
    except Exception as e:  # noqa: BLE001 - fail-soft by design
        print(f"fetch-ytdlp: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
