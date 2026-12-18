# Sameframe behind Traefik

```sh
# from this directory
printf 'SAMEFRAME_DOMAIN=watch.example.com\nACME_EMAIL=you@example.com\n' > .env
docker compose up -d
docker compose logs sameframe | grep -A3 "first admin"
```

Notes:

- Traefik proxies WebSockets and streams Server-Sent Events without extra middleware, and
  forwards `Host`, `Origin` and `X-Forwarded-*` unchanged.
- Do **not** add a compression middleware to the Sameframe router: the SPA is already
  precompressed and media streams must not be compressed.
- `respondingTimeouts.readTimeout` is raised because a single upload chunk can be 64 MiB.
- With an existing Traefik, copy the `sameframe` service and its labels, put it on the
  network Traefik watches, and rename `websecure` / `le` to your entrypoint and resolver.
