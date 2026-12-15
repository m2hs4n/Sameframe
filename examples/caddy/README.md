# Matinee behind Caddy (automatic HTTPS)

The simplest way to run Matinee on a public domain with a valid certificate.

```sh
# from this directory
echo "MATINEE_DOMAIN=watch.example.com" > .env
docker compose up -d
docker compose logs matinee | grep -A3 "first admin"   # the generated admin password
```

Requirements: a DNS `A`/`AAAA` record for the domain pointing at this host, and ports
80 and 443 reachable from the internet (Let's Encrypt validates through them).

What the setup does:

- Caddy obtains and renews the certificate and proxies everything to `matinee:8080`.
  WebSockets (`/api/rooms/*/ws`) and Server-Sent Events (`/api/events`) work out of the
  box; Caddy passes `Host` and `Origin` unchanged and sets `X-Forwarded-*`.
- `MATINEE_PUBLIC_URL=https://<domain>` turns on `Secure` cookies and the strict origin
  check; `MATINEE_TRUST_PROXY=true` makes login rate limiting use the real client IP.
- Matinee publishes no port of its own, so the proxy headers cannot be spoofed.

The compose file builds the image from this repository (`build: ../..`). To use a
published image, replace `build:` with `image: ghcr.io/OWNER/matinee:latest`.

An existing Caddy installation only needs the site block from [`Caddyfile`](Caddyfile)
with `reverse_proxy 127.0.0.1:8080` (publish Matinee's port on localhost only:
`127.0.0.1:8080:8080`).
