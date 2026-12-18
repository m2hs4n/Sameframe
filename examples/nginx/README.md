# Sameframe behind nginx

[`sameframe.conf`](sameframe.conf) is a complete server block covering everything Sameframe
needs from a proxy:

| Need | Setting |
|---|---|
| WebSocket upgrade on `/api/rooms/<id>/ws` | `Upgrade` / `Connection` headers, `proxy_http_version 1.1`, 1 h timeouts |
| Server-Sent Events on `/api/events` | `proxy_buffering off` (Sameframe also sends `X-Accel-Buffering: no`), 1 h read timeout |
| Upload chunks up to 64 MiB | `client_max_body_size 80m`, `proxy_request_buffering off` |
| Seeking in library files | `Range` / `If-Range` passed through, no response buffering |
| Origin check | `Host` passed unchanged; nginx never rewrites `Origin` |

## nginx on the host

1. Run Sameframe with its port on localhost only and the proxy settings:

   ```yaml
   # compose.yaml (repository root) — or put the two variables in .env
   ports:
     - "127.0.0.1:8080:8080"
   environment:
     SAMEFRAME_PUBLIC_URL: https://watch.example.com
     SAMEFRAME_TRUST_PROXY: "true"
   ```

2. Get a certificate (e.g. `certbot certonly --nginx -d watch.example.com`).
3. Copy `sameframe.conf` to `/etc/nginx/sites-available/`, replace `watch.example.com`,
   enable it, then `nginx -t && systemctl reload nginx`.

## nginx in Docker

[`compose.yaml`](compose.yaml) runs both containers. It expects certificates under
`/etc/letsencrypt` on the host and rewrites the upstream to the `sameframe` service.

```sh
echo "SAMEFRAME_DOMAIN=watch.example.com" > .env
docker compose up -d
```
