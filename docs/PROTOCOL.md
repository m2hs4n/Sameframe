# Sameframe — Wire protocol

The contract between `server/` and `web/`. If the two disagree, this file wins; change it
first, then the code.

Production mode, guests, plans, orders and the fields they add to the shapes below (`User.email`,
`User.guest`, `UserRef.guest`, `RoomSettings.guestAccess`, `RoomInfo.capacity` / `demo` /
`suspended` / `calls` / `guestLink`, `GET /site`, `GET /account`, the error codes
`plan_required`, `quota_exceeded`, `limit_reached`, `room_full`, `signup_closed`,
`bad_gateway`) are specified in [PRODUCTION.md](PRODUCTION.md) §10.

Conventions

- Base path `/api`. Bodies are JSON (`Content-Type: application/json`) unless stated.
- JSON keys are `camelCase`. Ids are opaque strings. Times are epoch **milliseconds**
  (numbers). Durations and positions are **seconds** (floats).
- Auth is the session cookie `sameframe_session`. Every endpoint except `POST /auth/login`,
  `GET /invites/:code`, `POST /auth/register` and `GET /health` requires it → `401` otherwise.
- State-changing requests (`POST`/`PATCH`/`PUT`/`DELETE`) and WebSocket upgrades must carry
  an `Origin` header matching the request host (or `SAMEFRAME_PUBLIC_URL`) → `403` otherwise.
- Errors: non-2xx with

  ```json
  { "error": { "code": "forbidden", "message": "You are not allowed to upload files." } }
  ```

  Codes: `bad_request` 400, `unauthorized` 401, `forbidden` 403, `not_found` 404,
  `conflict` 409, `too_large` 413, `unsupported_media` 415, `rate_limited` 429,
  `internal` 500, plus `wrong_password` 400 (see §2.2). `message` is safe to show to the user.

---

## 1. Shared types

```ts
type User = {
  id: string;
  username: string;
  displayName: string;
  avatarColor: string;          // "#rrggbb"
  role: "admin" | "user";
  canCreateRooms: boolean;      // admins: always true
  canUpload: boolean;
  canDownload: boolean;
  canManageLibrary: boolean;
  disabled: boolean;
  createdAt: number;
  lastSeenAt: number | null;
};

type UserRef = { id: string; name: string; avatarColor: string };   // name = displayName

type RoomSettings = {
  listed: boolean;              // shown on everyone's dashboard
  locked: boolean;              // no new joins (existing known members may still enter)
  defaultControl: boolean;      // member defaults
  defaultQueue: boolean;
  defaultChat: boolean;
  defaultCall: boolean;         // microphone / camera
  autoplayNext: boolean;
};

type RoomInfo = {
  id: string;
  name: string;
  ownerId: string;
  owner: UserRef;
  settings: RoomSettings;
  createdAt: number;
  lastActiveAt: number;
  online: number;               // connected users right now
  nowPlaying: { title: string; thumbnail: string | null; kind: "video" | "audio" } | null;
};

type Media = {
  id: string;                   // unique per queue entry
  source: "youtube" | "file" | "direct" | "hls";
  kind: "video" | "audio";
  url: string;                  // youtube: canonical watch URL; file: "/api/files/{id}/stream"
  ref: string | null;           // youtube video id | file id | null
  title: string;
  thumbnail: string | null;     // absolute URL or "/api/files/{id}/thumb"
  duration: number | null;      // seconds if known
  addedBy: UserRef;
  addedAt: number;
  subtitles: Subtitle[];        // source "file": the file's tracks; otherwise []
};

type Playback = {
  media: Media | null;
  playing: boolean;
  position: number;             // seconds, valid at server time `at`
  rate: number;                 // 0.25 … 3
  at: number;                   // server epoch ms; may be up to 1500 ms in the future
  seq: number;
};

type RoomRole = "owner" | "moderator" | "member";
type Perms = { control: boolean; queue: boolean; chat: boolean; call: boolean };   // effective
type PermOverrides = { control: boolean | null; queue: boolean | null; chat: boolean | null;
                       call: boolean | null };

type RtcPeer = {
  peerId: string;               // opaque id of one call session (one per user)
  user: UserRef;
  audio: boolean;               // microphone on
  video: boolean;               // camera on
};
type IceServer = { urls: string | string[]; username?: string; credential?: string };

type Member = {
  user: UserRef;
  role: RoomRole;               // global admins are reported as "owner"-equivalent via isAdmin
  isAdmin: boolean;
  perms: Perms;                 // effective
  overrides: PermOverrides;     // raw per-member overrides
  status: "idle" | "ready" | "buffering" | "error";
  connections: number;          // tabs/devices
};

type ChatMessage = {
  id: string;
  kind: "user" | "system";
  user: UserRef | null;         // null for system
  text: string;
  at: number;
};

type Folder = { id: string; parentId: string | null; name: string; createdBy: UserRef | null; createdAt: number };

type LibraryFile = {
  id: string;
  folderId: string | null;
  name: string;                 // display name incl. extension
  size: number;                 // bytes
  mime: string;
  kind: "video" | "audio";
  duration: number | null;
  width: number | null;
  height: number | null;
  videoCodec: string | null;
  audioCodec: string | null;
  container: string | null;
  compat: "ok" | "transcode";   // "transcode": may not play in browsers until converted
  status: "processing" | "ready" | "failed";
  error: string | null;
  thumbnail: string | null;     // "/api/files/{id}/thumb?v=…" or null
  owner: UserRef | null;
  source: "upload" | "download";
  sourceUrl: string | null;
  subtitles: Subtitle[];        // ready tracks, ordered by language then label
  createdAt: number;
};

type Subtitle = {
  id: string;
  fileId: string;
  label: string;                // 1–80 chars, e.g. "English", "فارسی (SDH)"
  language: string | null;      // BCP 47 tag ("en", "fa", "pt-BR") or null if unknown
  origin: "embedded" | "upload" | "download";
  url: string;                  // "/api/subtitles/{id}.vtt?v=…"
  createdAt: number;
};

type DownloadJob = {
  id: string;
  url: string;
  title: string | null;
  thumbnail: string | null;
  folderId: string | null;
  quality: "best" | "2160" | "1440" | "1080" | "720" | "480";
  status: "held" | "scheduled" | "queued" | "probing" | "downloading" | "processing"
        | "completed" | "failed" | "cancelled";
  progress: number;             // 0 … 1
  speed: number | null;         // bytes/s
  eta: number | null;           // seconds
  error: string | null;
  fileId: string | null;
  startAt: number | null;       // scheduled start
  createdBy: UserRef | null;
  createdAt: number;
  startedAt: number | null;
  finishedAt: number | null;
};
```

---

## 2. REST

### 2.1 Health and meta

| Method | Path | Result |
|---|---|---|
| GET | `/health` | `{ "status": "ok", "version": "x.y.z" }` |
| GET | `/meta` | `{ version, passwordMinLength: number }` — public, no session needed |

### 2.2 Auth

| Method | Path | Body | Result |
|---|---|---|---|
| POST | `/auth/login` | `{ username, password }` | `{ user: User }` + `Set-Cookie`. Wrong credentials → `401`. Rate limited: 10 attempts / 5 min per IP+username → `429`. |
| POST | `/auth/logout` | – | `204`, clears cookie |
| GET | `/auth/me` | – | `{ user: User }` |
| PATCH | `/auth/me` | `{ displayName?, avatarColor? }` | `{ user: User }` |
| POST | `/auth/password` | `{ current, new }` | `204`. All other sessions of the user are revoked. |
| GET | `/invites/:code` | – | `{ valid: boolean }` (public) |
| POST | `/auth/register` | `{ code, username, password, displayName? }` | `{ user: User }` + cookie (public; needs a valid invite) |

Validation: `username` 3–32 chars `[a-zA-Z0-9_.-]`, unique case-insensitively; `password`
`SAMEFRAME_PASSWORD_MIN_LENGTH`–200 chars (default minimum 8; in private mode 1, any
non-empty password; the same rule applies everywhere a password is set, including `SAMEFRAME_ADMIN_PASSWORD`); `displayName` 1–40 chars (defaults to username); `avatarColor` `#rrggbb`.

### 2.3 Admin (role `admin` only → `403` otherwise)

| Method | Path | Body | Result |
|---|---|---|---|
| GET | `/admin/users` | – | `{ users: User[] }` |
| POST | `/admin/users` | `{ username, password, displayName?, role?, canCreateRooms?, canUpload?, canDownload?, canManageLibrary? }` | `{ user }` `201` |
| PATCH | `/admin/users/:id` | any of `{ displayName, role, canCreateRooms, canUpload, canDownload, canManageLibrary, disabled, password }` | `{ user }`. Disabling or changing password revokes sessions and closes sockets. An admin cannot demote, disable or delete themselves; the last admin cannot be removed. |
| DELETE | `/admin/users/:id` | – | `204` |
| GET | `/admin/invites` | – | `{ invites: Invite[] }` |
| POST | `/admin/invites` | `{ maxUses?: number (default 1), expiresInHours?: number (default 168), canCreateRooms?, canUpload?, canDownload?, canManageLibrary? }` | `{ invite: Invite }` `201` |
| DELETE | `/admin/invites/:code` | – | `204` |
| GET | `/admin/stats` | – | `{ users, rooms, files, libraryBytes, diskFreeBytes, diskTotalBytes, version, ffmpegVersion, ytdlpVersion }` |

```ts
type Invite = { code: string; maxUses: number; uses: number; expiresAt: number; createdAt: number;
                canCreateRooms: boolean; canUpload: boolean; canDownload: boolean; canManageLibrary: boolean };
```

New-user defaults when a flag is omitted: `canCreateRooms: true`, others `false`.
The invite link the UI shows is `{origin}/invite/{code}`.

### 2.4 Rooms

| Method | Path | Body | Result |
|---|---|---|---|
| GET | `/rooms` | – | `{ mine: RoomInfo[], listed: RoomInfo[], recent: RoomInfo[] }` — `mine`: owned; `listed`: listed rooms not owned; `recent`: other rooms the user has joined, by last visit (max 20). No room appears twice. |
| POST | `/rooms` | `{ name, settings?: Partial<RoomSettings> }` | `{ room: RoomInfo }` `201`. Needs `canCreateRooms`. |
| GET | `/rooms/:id` | – | `{ room: RoomInfo, banned: boolean }` |
| PATCH | `/rooms/:id` | `{ name?, settings?: Partial<RoomSettings> }` | `{ room }`. Owner/admin. Also broadcast to the live room. |
| DELETE | `/rooms/:id` | – | `204`. Owner/admin. Connected clients receive `kicked {reason:"room_deleted"}`. |
| GET | `/rooms/:id/ws` | – | WebSocket upgrade (§3). `403` if banned, or locked and never joined; `404` if unknown. |

Defaults: `listed: false, locked: false, defaultControl: true, defaultQueue: true,
defaultChat: true, defaultCall: true, autoplayNext: true`. `name` 1–60 chars.

### 2.5 Media resolve

| Method | Path | Body | Result |
|---|---|---|---|
| POST | `/media/resolve` | `{ url }` | `{ media: { source, kind, url, ref, title, thumbnail, duration }, embeddable: boolean }` |

Classification never fetches the given host. YouTube: watch / `youtu.be` / shorts / embed /
live / music URLs → `youtube`, title and thumbnail from YouTube oEmbed (3 s timeout; on
failure title = `"YouTube video"`). `.m3u8` → `hls`. Audio extensions
(`mp3 m4a aac ogg oga opus flac wav weba`) → `direct` audio. Video extensions
(`mp4 m4v webm mov ogv mkv`) → `direct` video. Any other http(s) URL → `direct` video with
`embeddable: false` (the UI warns it may not play and offers "Download to library").
Non-http(s) → `400`.

### 2.6 Library

| Method | Path | Body / query | Result |
|---|---|---|---|
| GET | `/library` | `?folder={id}` (omit for root) | `{ folder: Folder \| null, breadcrumbs: Folder[], folders: Folder[], files: LibraryFile[] }` (folders by name, files by name) |
| GET | `/library/search` | `?q=` (min 2 chars), `?kind=video\|audio` | `{ files: LibraryFile[] }` (max 100) |
| GET | `/library/folders` | – | `{ folders: Folder[] }` — the whole tree, flat (for pickers) |
| POST | `/folders` | `{ name, parentId: string \| null }` | `{ folder }` `201`. Needs `canUpload`. Duplicate sibling name → `409`. |
| PATCH | `/folders/:id` | `{ name?, parentId? }` | `{ folder }`. Creator, `canManageLibrary`, admin. Moving into itself/descendant → `400`. |
| DELETE | `/folders/:id` | – | `204`. Recursive. Same rights as PATCH. |
| GET | `/files/:id` | – | `{ file: LibraryFile }` |
| PATCH | `/files/:id` | `{ name?, folderId? }` | `{ file }`. Owner, `canManageLibrary`, admin. |
| DELETE | `/files/:id` | – | `204`. Same rights. |
| POST | `/files/:id/convert` | – | `{ file }` `202` — starts an H.264/AAC transcode; `status` becomes `processing`. Same rights as PATCH. |
| GET | `/files/:id/stream` | `Range` supported | media bytes, `200`/`206`. `409` while `processing`. |
| GET | `/files/:id/thumb` | – | `image/webp`, cacheable; `404` if none |
| GET | `/files/:id/download` | – | same bytes with `Content-Disposition: attachment` |

Names: 1–200 chars, no `/`, `\`, or control characters.

#### Subtitles

| Method | Path | Body / query | Result |
|---|---|---|---|
| GET | `/files/:id/subtitles` | – | `{ subtitles: Subtitle[] }` |
| POST | `/files/:id/subtitles` | raw file bytes; `?filename=` (required, decides the format), `?label=`, `?language=`, `?encoding=` (optional override, an Encoding Standard label such as `windows-1256`) | `{ subtitle, detectedEncoding, preview: string[] }` `201` (`preview`: the first 5 cue texts). Owner, `canManageLibrary`, admin. |
| PATCH | `/subtitles/:id` | `{ label?, language? }` | `{ subtitle }`. Same rights. |
| PUT | `/subtitles/:id/encoding` | `{ encoding }` | `{ subtitle, preview }` — re-decodes the kept original with another encoding (uploads only). Same rights. |
| DELETE | `/subtitles/:id` | – | `204`. Same rights. |
| GET | `/subtitles/:id.vtt` | – | `text/vtt; charset=utf-8`, cacheable (`?v=` changes when the content does). Any signed-in user, like `/files/:id/stream`. |

Rules: accepted extensions `.srt`, `.vtt`, `.ass`, `.ssa`; body ≤ 5 MB (`413`); a file that
yields no cues → `422`; more than 32 tracks on one file → `409`; unknown `encoding` label →
`400`. Default `label` is the language's name when a language is known, else the file name
without extension. A change to a file's tracks emits the library event for that file and,
for rooms where that file is the current media or queued, a `playback` / `queue` broadcast
carrying the updated `Media.subtitles`. Subtitle choice is client-side only: there is no
WebSocket message for it. `POST /downloads` accepts `subtitles?: boolean` (default `true`):
fetch the subtitles the site offers (not auto-generated ones) with the video.

Decisions: `Subtitle.url` is `/api/subtitles/{id}.vtt?v=<content hash>`; the response has an
ETag and is `immutable` when `?v=` matches, `no-cache` otherwise. `detectedEncoding` uses
Encoding Standard names (`"UTF-8"`, `"windows-1256"`, `"UTF-16LE"`). `PUT …/encoding` on a
track that was not uploaded → `400`. No cues → `422` code `no_cues`; ffmpeg missing or
server shutting down → `503` code `unavailable`. `PATCH` with `language: null` clears the
language; tags are case-normalised. Default labels are English language names. Tracks can
be added while the file is still `processing`. `DownloadJob` gains `subtitles: boolean`;
when a download with subtitles fails, it is retried once without them.

### 2.7 Uploads (resumable)

| Method | Path | Body | Result |
|---|---|---|---|
| POST | `/uploads` | `{ name, size, folderId: string \| null }` | `{ upload: { id, received: 0, size, chunkSize } }` `201`. Needs `canUpload`. `size` > limit → `413`. |
| GET | `/uploads/:id` | – | `{ upload: { id, received, size, chunkSize } }` |
| PATCH | `/uploads/:id?offset=N` | raw bytes, `Content-Type: application/octet-stream` | `{ received }`. `offset` must equal the server's `received`, else `409` with the current value in `error.message` **and** an `Upload-Offset` response header. Writing past `size` → `400`. |
| POST | `/uploads/:id/complete` | – | `{ file: LibraryFile }` (`status: "processing"`). `409` if `received != size`. |
| DELETE | `/uploads/:id` | – | `204` |

`chunkSize` is the recommended chunk size (8 MiB); the server accepts any chunk up to
64 MiB. Only the creator may touch an upload.

### 2.8 Downloads (server-side)

All need `canDownload`. Non-admins see and manage only their own jobs; admins see all.

| Method | Path | Body | Result |
|---|---|---|---|
| GET | `/downloads` | – | `{ downloads: DownloadJob[] }` newest first |
| POST | `/downloads/probe` | `{ url }` | `{ title, thumbnail, duration, isVideo, extractor }` (30 s timeout). Unsupported → `400`. |
| POST | `/downloads` | `{ url, folderId: string \| null, quality?: (default "1080"), startAt?: number \| null, hold?: boolean }` | `{ download }` `201`. `hold: true` → `held`; `startAt` in the future → `scheduled`; else `queued`. |
| POST | `/downloads/:id/start` | – | `{ download }` — `held`/`scheduled` → `queued` |
| POST | `/downloads/:id/cancel` | – | `{ download }` — any active state → `cancelled` |
| POST | `/downloads/:id/retry` | – | `{ download }` — `failed`/`cancelled` → `queued` |
| DELETE | `/downloads/:id` | – | `204` — removes a finished/failed/cancelled/held job record (not the file) |

### 2.9 Events (Server-Sent Events)

`GET /events` → `text/event-stream`. A comment line every 20 s keeps it alive.

| `event:` | `data:` | Sent to |
|---|---|---|
| `download` | `DownloadJob` | job creator and admins |
| `download.removed` | `{ id }` | job creator and admins |
| `file` | `LibraryFile` (created or updated) | everyone |
| `file.removed` | `{ id, folderId }` | everyone |
| `folder` | `{ parentId }` — "this folder's listing changed" | everyone |

Progress events for one job are throttled to at most 2 per second.

---

## 3. Room WebSocket

`GET /api/rooms/:id/ws`. Text frames, one JSON object each, discriminated by `t`.
Maximum frame size 64 KB. The server sends WebSocket pings every 15 s and drops a
connection silent for 45 s.

### 3.1 Server → client

```ts
// First message after the upgrade. Complete room state.
{ t: "hello",
  self: { userId: string; role: RoomRole; isAdmin: boolean; perms: Perms },
  room: { id, name, ownerId, settings: RoomSettings },
  members: Member[],
  playback: Playback,
  queue: Media[],
  chat: ChatMessage[],          // last 100
  bans: UserRef[],              // only for owner/moderator/admin, else []
  now: number }                 // server epoch ms

{ t: "pong", c: number, s: number }

// Playback changed. `by` = who caused it (null = server, e.g. auto-advance).
{ t: "playback", playback: Playback, by: string | null,
  cause: "play" | "pause" | "seek" | "rate" | "media" | "ended" | "stop" }

{ t: "queue", queue: Media[] }                     // full replacement
{ t: "members", members: Member[] }                // full replacement (join/leave/role/perm change)
{ t: "status", userId: string, status: Member["status"] }
{ t: "room", room: { id, name, ownerId, settings } }
{ t: "bans", bans: UserRef[] }                     // to owner/moderators/admins
{ t: "chat", message: ChatMessage }
{ t: "self", self: { userId, role, isAdmin, perms } }   // your own role/perms changed

// The connection is about to be closed by the server; do not auto-reconnect.
{ t: "kicked", reason: "kick" | "ban" | "room_deleted" | "account_disabled" | "signed_out"
                      | "too_many_connections" }

// A command was refused. `re` echoes the command's `id` when it had one.
{ t: "error", code: "forbidden" | "bad_request" | "rate_limited" | "not_found" | "unsupported",
  message: string, re?: number }
```

### 3.2 Client → server

Every command may carry `id: number`; it is echoed in `error.re`. Successful commands are
not acknowledged individually — their effect arrives as a broadcast.

```ts
{ t: "ping", c: number }                                   // c = client monotonic ms

// --- playback (needs perms.control) ---
// `seq` = the Playback.seq the client last saw. Dropped silently when stale (see §3.3).
{ t: "play",  position: number, seq: number }
{ t: "pause", position: number, seq: number }
{ t: "seek",  position: number, seq: number }
{ t: "rate",  rate: number,     seq: number }              // 0.25 … 3

// --- reports (any member) ---
{ t: "status", status: "ready" | "buffering" | "error" }   // max 4 per second
{ t: "ended",  mediaId: string }                           // current media finished locally
{ t: "meta",   mediaId: string, duration?: number, title?: string }   // learned from the player

// --- queue (needs perms.queue) ---
// Exactly one of url / fileId. mode: "now" replaces the current media (old one is dropped),
// "next" inserts at the front of the queue, "last" appends (default).
// If nothing is playing, any mode starts the item immediately.
{ t: "queue.add", url?: string, fileId?: string, mode?: "now" | "next" | "last" }
{ t: "queue.remove", itemId: string }
{ t: "queue.move", itemId: string, toIndex: number }
{ t: "queue.play", itemId: string }                        // jump to this queued item now
{ t: "queue.next" }                                        // skip to next; stops if queue empty
{ t: "queue.clear" }
{ t: "stop" }                                              // unload current media (keeps queue)

// --- chat (needs perms.chat) ---
{ t: "chat", text: string }                                // 1–2000 chars; max 5 per 3 s

// --- moderation ---
{ t: "member.kick",  userId: string }                      // owner/moderator
{ t: "member.ban",   userId: string }                      // owner/moderator
{ t: "member.unban", userId: string }                      // owner/moderator
{ t: "member.perms", userId: string, overrides: Partial<PermOverrides> }   // owner/moderator
{ t: "member.role",  userId: string, role: "moderator" | "member" }        // owner
{ t: "room.transfer", userId: string }                     // owner: make this member the owner
{ t: "room.update", name?: string, settings?: Partial<RoomSettings> }      // owner
```

### 3.3 Server behaviour

**Join.** Upgrade allowed unless banned; if `locked`, only users with an existing
`room_members` row, the owner, and admins. On join the server upserts the membership row,
sends `hello` to the newcomer and `members` to the others. A user may hold several
connections; `Member.connections` counts them and a system chat line is emitted only for
the first join / last leave (debounced 3 s so a reload does not spam the chat).

**Effective permissions.** Owner, moderators, admins: all `true`. Members:
`override ?? room default` for each of the four.

**Playback commands.** With `now` = server time and
`expected = playing ? position + (now - at)/1000 * rate : position`:

| Command | Dropped when | Otherwise |
|---|---|---|
| `play` | no media; or already playing and `\|position - expected\| ≤ 1.0` | `playing=true, position=cmd.position, at=now` |
| `pause` | no media; or already paused and `\|position - playback.position\| ≤ 0.5` | `playing=false, position=cmd.position, at=now` |
| `seek` | no media; or `\|position - expected\| ≤ 0.5` | `position=cmd.position, at=now` (playing unchanged) |
| `rate` | no media; or equal to the current rate | re-base `position=expected, at=now`, then `rate=cmd.rate` |

Positions are clamped to `[0, duration]` when the duration is known. Lack of permission →
`error forbidden`. Each accepted command increments `seq` and broadcasts `playback`.

**Stale commands.** A command is stale — and dropped silently — only when, since the `seq`
it carries, playback was changed *by someone else*: another user's accepted playback
command, or any media change, stop, auto-advance or end of media (whoever caused it; old
positions are meaningless for new media). A user's own earlier play / pause / seek / rate
commands never make their later ones stale, so rapid repeated input (three quick seeks)
is applied in full. `meta` updates never make anything stale. A `seq` higher than the
current one is treated as current. The server remembers the origin of the last 64 changes;
a command older than that window is stale.

**Starting media.** When an item becomes current (queue add into an idle room,
`queue.play`, `queue.next`, auto-advance, mode `now`):
`playing=true, position=0, rate=1, at=now+1500` and `playback {cause:"media"}` is broadcast,
followed by `queue` if the queue changed.

**`ended`.** Accepted from any member when `mediaId` equals the current media id and, if
the duration is known, `expected ≥ duration - 3`. First valid report wins: if
`autoplayNext` and the queue is non-empty the next item starts (cause `"ended"`); otherwise
`playing=false, position=duration ?? expected` is broadcast (cause `"ended"`).
Independently, when the duration is known the server arms its own timer for
`duration + 2 s` of playback and advances by itself if no client reported.

**`meta`.** If the current media's duration is unknown and `mediaId` matches, store it and
re-broadcast `playback` with `seq + 1` and cause `"media"`, leaving position, `at` and
`playing` untouched.

**`queue.add`.** `url` is resolved exactly like `POST /media/resolve`. `fileId` must be a
`ready` library file → `Media { source:"file", url:"/api/files/{id}/stream", ref:id, … }`.
Queue length cap: 500. On success broadcast `queue` and/or `playback`.

**Moderation.** `kick`: every connection of the target receives `kicked {reason:"kick"}`
and is closed; they may rejoin. `ban`: same with `reason:"ban"`, `banned=1` persisted,
further upgrades are refused. Targets must be plain members unless the actor is the owner
or an admin; nobody can act on the owner; an admin can only be acted on by an admin.
`member.perms` merges overrides (`null` clears one), then broadcasts `members` and sends
`self` to the target. `member.role` likewise. `room.transfer` makes the target the owner
and the previous owner a moderator. `room.update` persists and broadcasts `room`, then
`members` (defaults may change effective perms) and `self` where it changed.

**System chat lines** (kind `system`): joined, left, was kicked, was banned, changed the
media ("Sam queued …", "Sam skipped …"). Not for play/pause/seek (too noisy; the UI shows
those as a transient toast from `playback.by`).

**Rate limits per connection.** 30 messages / second overall (excess → `error
rate_limited`, repeated abuse → close); `chat` 5 / 3 s; `status` 4 / s.

**Close codes.** `4001` kicked/banned/deleted (client must not reconnect), `4002` session
ended, `1001` server shutting down (client reconnects), `1008` protocol violation.

---

## 4. Clarifications

Decisions taken during implementation. They are part of the contract.

**HTTP**

- `POST /auth/login` on a disabled account with the right password → `403`. Only failed
  attempts count towards the rate limit; a successful login clears the counter.
- `POST /auth/register` → `200`. Invalid or expired invite → `403`. A taken username →
  `409` and the invite is not consumed.
- `POST /auth/password` with a wrong current password → `400` with code `wrong_password`;
  an invalid new password → `400` `bad_request`.
- Admin guards: acting on yourself (demote / disable / delete) → `400`; removing the last
  active admin → `409`. Invites accept `maxUses` 1–1000 and `expiresInHours` up to 8784.
- Sessions slide on any authenticated request, but only `GET /auth/me` re-issues the cookie
  with a fresh `Max-Age`. The SPA calls it on every boot.
- Origin check: a missing `Origin` on a state-changing request → `403`. With
  `SAMEFRAME_PUBLIC_URL` set the origin must equal it; otherwise its host must equal `Host`
  (or `X-Forwarded-Host` when `SAMEFRAME_TRUST_PROXY` is on). Development proxies must
  therefore **not** rewrite the origin (`changeOrigin: false` in Vite).
- `GET /rooms`: `listed` and `recent` omit rooms the user is banned from.
- Creating a room also creates the owner's membership row. Room ids are 10 characters,
  other ids 16, from `[A-Za-z0-9_-]`.

**WebSocket**

- `members` lists **connected** users only. Global admins keep their real room role and
  are reported with `isAdmin: true` and all permissions.
- A room is *idle* when it has no media **or** its last item has finished and the queue is
  empty. `queue.add` in any mode starts playback immediately in an idle room.
- Auto-advance (client `ended` or the server's own timer) broadcasts `playback` with
  `cause: "ended"`, `by: null`, followed by `queue`.
- A `meta` duration update broadcasts `playback` with `cause: "media"`, `by: null`, an
  incremented `seq`, and an **unchanged** `media.id`, position, `at` and `playing`.
  Clients reload the player only when `media.id` changes, never on the cause alone.
- Expected positions are clamped to `[0, duration]`; a `play` at 0 during the start
  lead-in is therefore deduplicated.
- `stop` needs the `queue` permission.
- Moderation: targeting yourself → `error bad_request`; unknown target or queue item →
  `error not_found`. Kicking an offline member is a no-op; banning an offline known member
  works.
- Sockets are closed with `kicked {reason:"signed_out"}` (code `4002`) on logout (that
  session), on password change (the user's other sessions) and on an admin password reset;
  with `account_disabled` (`4002`) when the account is disabled or deleted. Deleting a user
  deletes their rooms (`room_deleted`, `4001`).
- Reconnect policy for clients: never after `4001` / `4002`; always (with backoff) after
  `1001`, `1006`, `1008`, `1011`.
- System chat lines: joined, left, was kicked, was banned, queued *T*, started *T*,
  skipped *T*, stopped *T*, cleared the queue.

**Library**

- `breadcrumbs` run from the top-level folder down to the current folder, inclusive.
- Sibling folder names conflict case-insensitively (`409`).
- Deleting a folder: a creator without `canManageLibrary` gets `403` if the subtree holds
  folders or files owned by someone else.
- A remux or conversion changes the display name's extension (`.mp4` / `.m4a`). Remux and
  fast-start keep the main video and audio streams only.
- Not media → `status: "failed"`, `error: "This is not a playable audio or video file."`.
- A failed conversion returns the file to `ready` with the original bytes and
  `error: "Conversion failed: …"` — a `ready` file may therefore carry an `error`.
- `POST /files/:id/convert`: `400` on a failed file, `409` while processing.
- `stream` / `download`: `409` while processing, `404` for a failed file. Multi-range or
  malformed `Range` headers are ignored (full body, `200`). `HEAD` and `If-None-Match` are
  supported. Thumbnails are immutable; their URL carries a `?v=` version.
- Moving a file emits `file.removed` (old `folderId`) then `file`. Deleting a folder emits
  `file.removed` for every contained file, then `folder {parentId}`.

**Uploads**

- Wrong offset: `409`, `error.message` is the bare offset (e.g. `"1048576"`), and the
  `Upload-Offset` header carries the same number. Clients read the header.
- Someone else's upload → `404`. `size ≤ 0` → `400`. Not enough free disk → `413`. A chunk
  over 64 MiB → `413`. A chunk running past `size` → `400` and the chunk is discarded.
- If the connection drops mid-chunk, the bytes already received are kept.
- `complete` → `200`. If the target folder was deleted meanwhile, the file lands at the root.

**Downloads**

- Cancel applies to `held`, `scheduled`, `queued`, `probing`, `downloading`; `409` during
  `processing` and for finished jobs. `DELETE` applies to `held`, `scheduled`, `completed`,
  `failed`, `cancelled`; `409` for active jobs. Start / retry in the wrong state → `409`.
  A job the caller may not see → `404`.
- yt-dlp missing on the server: `probe`, create, start and retry → `400`
  `"yt-dlp is not installed on this server."`. Listing still works.
- A playlist URL → `400` from `probe`.
- `progress` tops out at `0.99` until the job is `completed`.
- The file's display name is the sanitised title plus the detected extension; its owner is
  the job's creator.
- After a restart, `probing` / `downloading` jobs return to `queued`.

**Events**

- The stream re-checks its session every 20 s: it ends within that time once the session
  is revoked or expired or the account is disabled, and a role change takes effect then.

**Limits and hardening**

- Login: a malformed username gets the same `401` as a wrong password and is not counted.
  Besides the per IP + username limit there is a per-IP limit of 30 failed attempts per
  5 min across all usernames (IPv6 counted per /64) → `429`. Concurrent attempts count.
- Request bodies: login, register and password change are capped at 8 KiB. An oversized
  JSON body on any route → `413` `too_large`.
- `POST /auth/password` also answers `400` `wrong_password` when the password was changed
  concurrently (e.g. by an admin) between verification and write.
- Uploads: at most 20 unfinished uploads per user → `429` `rate_limited`. The free-space
  check at creation counts the bytes still owed by every open upload plus a reserve
  (`SAMEFRAME_MIN_FREE_MB`). A chunk arriving while free space is below the reserve → `413`
  "The server is running out of disk space." and nothing is written.
- Downloads: creating or starting one below the reserve → `413` / the job fails with that
  message; a running job is checked every 5 s and stopped the same way.
- Accepted containers: MP4/MOV/M4A/3GP, Matroska/WebM, Ogg, MP3, FLAC, WAV, AAC, AVI,
  MPEG-TS, FLV, ASF. Anything else — including playlists such as HLS/DASH — ends `failed`
  "This is not a playable audio or video file." ffmpeg and ffprobe only ever read local
  files in these formats.
- Media links (`/media/resolve`, `queue.add`) are capped at 2048 bytes → `400`
  "That link is too long." Download URLs at 4096.
- WebSocket: at most 8 connections per user per room. A ninth closes the oldest with
  `kicked {reason:"too_many_connections"}` (`4001`, no reconnect). A connection whose
  session ended while it was joining is closed with `4002`.

---

## 5. Calls and reactions (WebSocket additions)

`hello` gains `call: { peers: RtcPeer[], max: number }` (who is in the room's call right
now). The WebSocket frame cap is 64 KB (SDP blobs); `rtc.signal.data` is capped at 32 KB.

### 5.1 Client → server

```ts
// Join the room's call (needs perms.call). Joining again from another connection of the
// same user moves the session: the previous one receives `rtc.left {reason:"moved"}`.
{ t: "rtc.join",  audio: boolean, video: boolean }
{ t: "rtc.leave" }
{ t: "rtc.state", audio: boolean, video: boolean }          // mic / camera toggled
// Opaque WebRTC signalling for one other participant: { description } or { candidate }.
{ t: "rtc.signal", to: string /* peerId */, data: object }

// A transient emoji over the player (needs perms.chat). Max 5 per 3 s.
{ t: "react", emoji: string }     // one of: 👍 ❤️ 😂 😮 😢 👏 🔥 🎉
```

### 5.2 Server → client

```ts
// Answer to rtc.join, to the joining connection only. Fresh ICE servers (TURN credentials
// are short-lived). `peers` = the others already in the call: send each of them an offer.
{ t: "rtc.joined", self: string /* your peerId */, peers: RtcPeer[], iceServers: IceServer[] }

{ t: "rtc.peer", peer: RtcPeer }                 // to everyone in the room: joined or changed
{ t: "rtc.peer.gone", peerId: string }           // to everyone in the room
{ t: "rtc.signal", from: string, data: object }  // to the addressed participant only
// Your own session ended without you asking.
{ t: "rtc.left", reason: "moved" | "forbidden" | "full" }

{ t: "reaction", userId: string, emoji: string } // to everyone in the room
```

### 5.3 Rules

- `rtc.join` without `perms.call` → `error forbidden`. Call already at `max` → `rtc.left
  {reason:"full"}`. Otherwise: `rtc.joined` to the sender, `rtc.peer` to the room.
- `rtc.signal` is relayed only when sender and target are both in this room's call;
  otherwise it is dropped silently. The server never inspects `data` beyond its size.
- `rtc.state` / `rtc.leave` from a connection that is not the user's call session are
  ignored. Closing that connection, being kicked or banned, or losing `perms.call`
  (`rtc.left {reason:"forbidden"}`) ends the session → `rtc.peer.gone` to the room.
- Signalling has its own budget per connection and 10 s — at most max(200, 40 × call max)
  messages and max(512 KiB, 64 KiB × call max) bytes of serialised `data` (320 messages and
  512 KiB at the default call size of 8) — so ICE trickle is never throttled by the general
  limit, and one participant cannot flood another. Over either → `error rate_limited`,
  nothing relayed; refused bytes still count until the window ends.
- `rtc.join`, `rtc.leave` and `rtc.state` together: at most 10 per 5 s per connection, on
  top of the general limit. A user's `rtc.join`s, across all their connections, are
  accepted at most 6 times per 10 s; a further one → `error rate_limited` and the current
  session is kept (refused joins do not count).
- Reactions: `react` is limited to 5 / 3 s and unknown emoji →
  `error bad_request`.
- Decisions: `rtc.peer` also reaches the joiner. Moving a session sends `rtc.left
  {reason:"moved"}` to the old connection, `rtc.peer.gone`, then `rtc.joined` / `rtc.peer`
  with a new `peerId`; a user already in a full call may still move. `rtc.state` is
  broadcast only when something changed. `rtc.signal.data` must be a JSON object; it is
  relayed with its string contents untouched (key order may change). `react` counts
  towards the general message limit; `rtc.signal` does not. `peerId`s are 12 random
  URL-safe characters; "greater" means plain string comparison.
- `meta.title` (≤ 200 chars) is accepted only for the current media, only when its source
  is `youtube` and its stored title is still the placeholder `"YouTube video"` (the oEmbed
  lookup failed), and only from a member who has `control` or `queue`; first report wins.
  Invisible format characters (soft hyphen, zero-width, bidi controls, BOM) are removed. It is broadcast like a duration update (`playback`,
  cause `"media"`, unchanged `media.id`). YouTube thumbnails never depend on oEmbed: they
  are `https://i.ytimg.com/vi/<id>/hqdefault.jpg`. A `meta` with neither field → `error
  bad_request`; an invalid `duration` rejects the whole message; a title that does not
  qualify (or is empty after whitespace is collapsed) is ignored without an error.
- Call state lives in memory only; it is never persisted. `member.perms` accepts `call` in
  `overrides`, `room.update` accepts `defaultCall`.
- ICE servers: `SAMEFRAME_ICE_SERVERS` (JSON, default one public STUN server) plus, when
  `SAMEFRAME_TURN_URLS` and `SAMEFRAME_TURN_SECRET` are set, a TURN entry with
  `username = "<unix-expiry>:<userId>"` and `credential = base64(HMAC-SHA1(secret,
  username))`, valid 12 h.
