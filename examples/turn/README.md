# Sameframe with a TURN relay (coturn)

Calls are peer-to-peer: every pair of participants connects directly, and the default
public STUN server is enough for most of them. Some pairs cannot connect directly
(symmetric NAT, many mobile carriers, corporate networks) and need a **TURN relay** that
forwards their audio and video. This example runs the official
[`coturn/coturn`](https://hub.docker.com/r/coturn/coturn) image next to Sameframe; Sameframe
hands each participant short-lived credentials for it. Background and costs:
[DEPLOYMENT.md → Voice and video calls](../../docs/DEPLOYMENT.md#voice-and-video-calls).

| File | Purpose |
|---|---|
| [`compose.yaml`](compose.yaml) | Sameframe + coturn; passes the secret, realm and public IP from `.env` |
| [`turnserver.conf`](turnserver.conf) | coturn settings: `use-auth-secret`, relay port range, public peers only, no CLI |
| [`.env.example`](.env.example) | the variables to fill in |

## Setup with HTTPS (together with the Caddy example)

Calls need HTTPS, so on a real domain run this file together with
[examples/caddy](../caddy/README.md). The project name `sameframe-caddy` keeps the data
volume of an existing Caddy setup.

```sh
# from this directory; variables go into ../caddy/.env (the project directory), which
# already holds SAMEFRAME_DOMAIN. Replace 203.0.113.7 with this host's public IPv4.
printf 'TURN_SECRET=%s\nTURN_EXTERNAL_IP=%s\n' "$(openssl rand -hex 32)" 203.0.113.7 >> ../caddy/.env
docker compose -p sameframe-caddy -f ../caddy/compose.yaml -f compose.yaml up -d
```

Use the same three-part command (`-p sameframe-caddy -f ../caddy/compose.yaml -f
compose.yaml`) for `logs`, `pull`, `down` and so on. Sameframe itself is then published on
`127.0.0.1` only; the public reaches it through Caddy.

## Setup alone

```sh
# from this directory
cp .env.example .env
$EDITOR .env                # TURN_SECRET, TURN_EXTERNAL_IP, SAMEFRAME_DOMAIN
docker compose up -d
docker compose logs sameframe | grep -A3 "first admin"
```

Sameframe is published on `http://localhost:8080` only (`127.0.0.1`): browsers allow the
camera and microphone on `localhost` but not on plain-http LAN or internet addresses.
Behind another HTTPS proxy, change the `ports:` line accordingly and set
`SAMEFRAME_PUBLIC_URL` / `SAMEFRAME_TRUST_PROXY` as in
[DEPLOYMENT.md](../../docs/DEPLOYMENT.md#reverse-proxy-and-https).

## DNS and ports

`SAMEFRAME_DOMAIN` must resolve **directly** to this host (not through a CDN proxy such as
Cloudflare's orange cloud: TURN is not HTTP). Open these ports on the host firewall and,
behind a home router, forward them to the host:

| Port | Protocol | For |
|---|---|---|
| 80, 443 | tcp (+ 443/udp) | Caddy (HTTPS), when combined |
| 3478 | udp **and** tcp | STUN and TURN |
| 5349 | tcp | TURN over TLS (`turns:`), only if you add a certificate |
| 49160–49359 | udp | relay ports (`min-port` / `max-port` in `turnserver.conf`) |

The relay range is what carries the media. Docker's bridge network is a NAT, so every
port of the range must be published explicitly (as in `compose.yaml`) and coturn must be
told the public address (`TURN_EXTERNAL_IP`) to put in its relay candidates. Alternatively
run coturn with `network_mode: host` and no `ports:`; that avoids Docker's per-port proxy
and suits larger ranges.

Each participant's connection to each other participant reserves one relay port per TURN
URL while it connects (two URLs here: UDP and TCP), so a full 8-person call can use about
8 × 7 × 2 = 112 ports. 200 ports cover one full call with room to spare; widen the range
in both files for several large calls at once.

## What the configuration does

- **`use-auth-secret` + `--static-auth-secret`**: no user database. Sameframe computes
  `username = "<unix expiry>:<user id>"` and `credential = base64(HMAC-SHA1(secret,
  username))`, valid 12 hours, and sends them only to people who join a call. coturn
  checks the HMAC and the expiry.
- **`SAMEFRAME_ICE_SERVERS`** points STUN at this coturn instead of Google's public server,
  so no third party sees the participants' addresses.
- **`denied-peer-ip`** for loopback, private, carrier-grade NAT, link-local and
  documentation ranges, plus **`no-multicast-peers`**: the relay only talks to public
  addresses, so it cannot be used to reach this host or your internal network.
- **`no-cli`**, **`fingerprint`**, no TLS 1.0/1.1, logs to stdout (`docker compose logs
  coturn`).
- **`--realm`** is the domain. **`--external-ip`** is the public address; with several
  public addresses or IPv6, see coturn's `external-ip` documentation.

The secret is used verbatim (Sameframe does not trim it). Keep it to letters and digits —
`openssl rand -hex 32` — because it travels on coturn's command line.

### TLS (optional)

Plain `turn:` on 3478 over UDP or TCP works on most networks. Some corporate networks
only let TLS through; for them mount a certificate and key readable by coturn's user
(`nobody`) into the container, uncomment `cert=` / `pkey=` in `turnserver.conf`, and add
`turns:<domain>:5349?transport=tcp` to `SAMEFRAME_TURN_URLS` in `compose.yaml`
(comma-separated). Caddy's certificates are owned by root inside its volume, so copy them
out (for example with a renewal hook or a small cron job) rather than mounting them.

## Verify the relay

1. Create credentials the way Sameframe does (valid for one hour; the part after `:` is
   arbitrary):

   ```sh
   secret=$(sed -n 's/^TURN_SECRET=//p' .env)   # or ../caddy/.env
   u="$(( $(date +%s) + 3600 )):test"; printf 'username:   %s\ncredential: %s\n' "$u" "$(printf '%s' "$u" | openssl dgst -sha1 -hmac "$secret" -binary | base64)"
   ```

   The same pipeline reproduces Sameframe's test vector: `printf '%s' 1700043200:user1 |
   openssl dgst -sha1 -hmac north-secret -binary | base64` prints
   `y47pabsweBM1YlQX70wa8zgFhFA=`.

2. Open the WebRTC [Trickle ICE](https://webrtc.github.io/samples/src/content/peerconnection/trickle-ice/)
   page, remove the default server, add `turn:watch.example.com:3478?transport=udp` with
   that username and credential, and click **Gather candidates**.
3. A line of type **`relay`** whose address is `TURN_EXTERNAL_IP` means the relay works.
   Repeat with `?transport=tcp`. No relay candidate: check the logs
   (`docker compose logs coturn`): "401" means a wrong secret or expired username;
   nothing at all means 3478 is blocked or the DNS name points elsewhere.

A relay candidate proves allocation works. If calls still fail only when relayed (one-way
or no audio), the relay port range is blocked or not published.

In a call, the browser's WebRTC internals (`chrome://webrtc-internals`, Firefox
`about:webrtc`) show which candidate pair is in use: `relay` means the call goes through
coturn.
