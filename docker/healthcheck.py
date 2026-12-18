"""Container health check: GET /api/health on the port from SAMEFRAME_BIND.

Python is already in the image for yt-dlp, so no curl/wget is needed.
"""

import json
import os
import sys
import urllib.request

bind = os.environ.get("SAMEFRAME_BIND", "").strip() or "0.0.0.0:8080"
port = bind.rsplit(":", 1)[-1]
try:
    with urllib.request.urlopen(f"http://127.0.0.1:{port}/api/health", timeout=4) as res:
        ok = json.load(res).get("status") == "ok"
except Exception as e:  # noqa: BLE001
    print(f"unhealthy: {e}", file=sys.stderr)
    sys.exit(1)
sys.exit(0 if ok else 1)
