# Sameframe behind Caddy (automatic HTTPS)

The simplest way to run Sameframe on a public domain with a valid certificate.

```sh
# from this directory
echo "SAMEFRAME_DOMAIN=watch.example.com" > .env
docker compose up -d
docker compose logs sameframe | grep -A3 "first admin"   # the generated admin password
```

Requirements: a DNS `A`/`AAAA` record for the domain pointing at this host, and ports
80 and 443 reachable from the internet (Let's Encrypt validates through them).

What the setup does:

- Caddy obtains and renews the certificate and proxies everything to `sameframe:8080`.
  WebSockets (`/api/rooms/*/ws`) and Server-Sent Events (`/api/events`) work out of the
  box; Caddy passes `Host` and `Origin` unchanged and sets `X-Forwarded-*`.
- `SAMEFRAME_PUBLIC_URL=https://<domain>` turns on `Secure` cookies and the strict origin
  check; `SAMEFRAME_TRUST_PROXY=true` makes login rate limiting use the real client IP.
- Sameframe publishes no port of its own, so the proxy headers cannot be spoofed.

The compose file builds the image from this repository (`build: ../..`). To use a
published image, replace `build:` with `image: ghcr.io/OWNER/sameframe-production:latest`.

An existing Caddy installation only needs the site block from [`Caddyfile`](Caddyfile)
with `reverse_proxy 127.0.0.1:8080` (publish Sameframe's port on localhost only:
`127.0.0.1:8080:8080`).
