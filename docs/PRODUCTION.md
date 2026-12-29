# Sameframe — Production edition

One image, two modes. `SAMEFRAME_MODE=production` (default) is a product somebody can put
online and sell: open sign-up, plans the operator defines, quotas per plan, a demo for
visitors, a landing page. `SAMEFRAME_MODE=private` turns the same server into the invite-only
one described in the other documents.

This file is the contract for everything production mode adds. Where it disagrees with
`ARCHITECTURE.md`, `PROTOCOL.md` or `DESIGN.md` for production mode, this file wins; the private
mode keeps its behaviour unless a section says "both modes".

Words: the **operator** runs the server and is its `admin`. A **subscriber** is a user with
an active plan. A **guest** has no account and came in through a public room link.

---

## 1. Decisions

| Question | Decision | Why |
|---|---|---|
| One edition or two? | Two editions on two branches with their own version numbers: `main` is the self-hosted edition and stays as it is; `production` is this one and contains `main` plus everything in this document. | The self-hosted edition must not carry the shop. Shared fixes are made on `main` and merged into `production`, never the other way. |
| Mode switch | Inside this edition the mode is still read once at start: `production` by default, `private` for tests and for comparing behaviour. | The private behaviour is the base the product features are added to; keeping it runnable keeps it tested. |
| Database | SQLite stays, in both modes. | The server is one process by design (rooms are in-memory actors), so it cannot be scaled out by adding a database server. SQLite in WAL mode carries this workload for thousands of accounts, has no second service to run or secure, and backs up as one file. A second SQL dialect would double the queries, migrations and tests. |
| Who sells? | The operator. One shop, the operator's plans. | "Marketplace" here means the plan shop of one installation, not many vendors. |
| Payments | Built in: free plans, manual payments (the operator confirms), voucher codes. Optional: Stripe Checkout. | Manual and vouchers work in every country and with any payment method; Stripe is the common card processor where it is available. All of them end in the same thing: a paid order. |
| Billing model | Every purchase buys one period of one plan. No automatic renewal. | The same rule for every payment method; nothing is charged that nobody clicked. |
| Library | Private per user in production mode. | Paying customers must not see each other's files. |
| Public links | Per room, both modes: people without an account join as guests. | Asked for; also the natural way to fill the seats a plan pays for. |
| Password minimum | Default 8 in production mode (still set by `SAMEFRAME_PASSWORD_MIN_LENGTH`). | A public site is guessed at; a private one is not. |

---

## 2. Configuration

| Variable | Default | Purpose |
|---|---|---|
| `SAMEFRAME_MODE` | `production` | `production` or `private`. Anything else stops the server at start. |
| `SAMEFRAME_STRIPE_SECRET_KEY` | *(unset)* | Enables Stripe Checkout (§7.4) together with the next one. |
| `SAMEFRAME_STRIPE_WEBHOOK_SECRET` | *(unset)* | Signing secret of the webhook endpoint. |

Amounts: `priceMinor` counts in the fraction digits that `Intl.NumberFormat` reports for
the currency (2 for USD and EUR, 0 for JPY, and 0 for IRR although ISO 4217 lists 2); the
plan editor converts with the same rule.

In production mode `SAMEFRAME_PUBLIC_URL` should be set (links in the UI, payment return URLs);
the server logs a warning at start when it is not. Everything else the operator sets in the
admin UI (§8) and is stored in the database.

---

## 3. Accounts

### 3.1 Sign-up (production)

- `POST /auth/signup` creates an account and signs it in. An e-mail address is required
  and unique (compared case-insensitively). It is shown only to its owner and to admins.
- Sign-in accepts the username or the e-mail address.
- Sign-up can be closed by the operator (`signupOpen`); accounts can then only be created by
  an admin or by invite, as in private mode. Invites keep working in production mode.
- Limit: 5 sign-ups per IP address per hour → `429`.
- A user can delete their own account (`POST /account/delete`, password required). Their
  rooms, files, folders, orders' link to them and sessions go with it.
- In production mode deleting a user (by themselves or an admin) deletes their files and
  folders from disk too. In private mode files are kept, as before.

### 3.2 What an account may do (production, role `user`)

The capability flags on `User` are **derived** in production mode; the stored columns are
ignored for role `user`. `canManageLibrary` is always `false`.

| | No active plan | Active plan |
|---|---|---|
| Sign in, profile, see plans, buy, redeem | yes | yes |
| Demo room (§6) | yes | yes |
| Join somebody's room by link | yes (takes a seat) | yes |
| Create rooms (`canCreateRooms`) | no | up to `maxRooms` owned rooms |
| Library, uploads (`canUpload`) | sees and may delete own files, nothing else | when `storageBytes > 0` |
| Server-side downloads (`canDownload`) | no | when `downloads` and `storageBytes > 0` |
| Calls in own rooms | – | when `calls` |
| Public link on own rooms | – | when `publicLinks` |

Admins are never limited. In private mode nothing here applies.

### 3.3 Guests (both modes)

- A room with `guestAccess` on has a link `{origin}/g/{token}`. Whoever opens it without
  being signed in types a name and is in the room. Someone who is signed in is sent to
  `/room/{id}`.
- A guest is a row in `users` with `guest_room_id` set: generated username (`guest-…`), no
  usable password, role `user`, no capabilities. `User.guest` and `UserRef.guest` are `true`.
- **A guest session is deny-by-default.** One allowlist (`server/src/auth/guard.rs`)
  decides what it may call: `GET /health`, `GET /meta`, `GET /site`, `GET
  /site/legal/:doc`, `GET`/`POST /guest/:token`, `GET /auth/me`, `POST /auth/logout`, `GET
  /rooms/{its room}`, the WebSocket of its room, and `stream` / `thumb` / subtitle bytes of
  files that room is playing or has queued. Everything else → `403`, signing in and
  signing up included: the UI signs a guest out first (which deletes the guest).
- In the room a guest is a member whose `control` and `queue` default to **off** whatever
  the room defaults are; `chat` and `call` follow the room defaults. The owner can change
  each one per guest like for any member.
- Guest sessions last 24 hours. Guests are deleted when their session ends, when they are
  kicked or banned, when the room is deleted, when `guestAccess` is switched off and when
  the link is reset (connected guests receive `kicked {reason:"guest_access_off"}`).
  A task removes leftover guests hourly.
- Limits: 10 guest joins per IP per 10 minutes; a guest takes a seat (§5.2).
- Who may switch it on: production — the room **owner's** plan has `publicLinks` (rooms owned
  by an admin always may); whoever flips the switch, the owner's plan decides. Private —
  the site setting `guestLinks` (default off) allows it for every room.
- A link works only while that is still true: when the owner's plan loses `publicLinks` or
  the site setting is switched off, `GET`/`POST /guest/:token` answer `404` from then on
  and `RoomInfo.guestLink` is `null`, while `settings.guestAccess` keeps its value.
- `guestAccess` is changed with `PATCH /rooms/:id` only; the WebSocket `room.update`
  refuses a change to it (removing guests is a database operation).
- Known limit: a banned guest can come back under a new name while the link is valid. The
  owner's remedy is to reset or switch off the link.

---

## 4. Plans and subscriptions

### 4.1 Plan

```ts
type Plan = {
  id: string;
  name: string;                 // 1–40
  description: string;          // 0–200, one line under the name
  perks: string[];              // 0–8 extra lines for the pricing card, each 1–80
  priceMinor: number;           // integer ≥ 0 in the currency's smallest unit; 0 = free plan
  currency: string;             // ISO 4217, upper case ("USD", "EUR", "IRR")
  periodDays: number;           // 0 = never expires, else 1–3650
  storageMb: number;            // 0 = no storage (streaming only), max 10 000 000
  maxViewers: number;           // 1–500: people in one room at once, the owner included
  maxRooms: number;             // 1–100 rooms owned
  downloads: boolean;           // server-side downloads into the library
  calls: boolean;               // voice / video calls in the owner's rooms
  publicLinks: boolean;         // guest links on the owner's rooms
  visible: boolean;             // on the pricing page and buyable
  highlight: boolean;           // "Most popular" card; at most one plan
  sort: number;                 // ascending on the pricing page
  createdAt: number;
  subscribers?: number;         // admin responses only: active subscriptions
};
```

A plan that is not `visible` cannot be bought but still works for people who have it, for
vouchers and for admin grants. A plan can be deleted when no active subscription uses it;
orders and vouchers keep the plan's name. Setting `highlight` on one plan clears it on the
others.

### 4.2 Subscription

One per user at most. It carries a **copy** of the plan's limits taken when it was paid, so
editing a plan never changes what somebody already bought.

```ts
type Limits = { storageBytes: number; maxViewers: number; maxRooms: number;
                downloads: boolean; calls: boolean; publicLinks: boolean };

type Subscription = {
  planId: string | null;        // null if the plan was deleted since
  planName: string;
  limits: Limits;
  startedAt: number;
  expiresAt: number | null;     // null = never
  active: boolean;              // expiresAt === null || expiresAt > now
};
```

Applying a paid order for plan P with period D days:

- The user has an active subscription to the same plan → the limits are refreshed from P
  and `expiresAt` moves forward by D days (stays `null` if it was `null`; becomes `null` if
  D is 0).
- Otherwise → the subscription is replaced: starts now, ends in D days (`null` if D is 0).
  Time left on another plan is not carried over; the UI says so before the purchase.

Expiry is evaluated when it matters (every check reads `expiresAt`); there is no job that
flips a flag. A film that is playing is not interrupted when the plan runs out.

### 4.3 After a plan ends

- The user's rooms are **suspended**: `RoomInfo.suspended` is true and nobody can enter
  (`402 plan_required`), the owner included. Nothing is deleted.
- Files stay and count; the owner can delete them. Nothing can be added.
- Buying any plan lifts the suspension. If the new plan allows fewer rooms than the user
  owns, all of them keep working and no new one can be created; if it allows less storage
  than is used, nothing can be added until enough is deleted.

---

## 5. Limits (production)

### 5.1 Storage

`used` for a user = bytes of their library files + the declared size of their open uploads
+ the bytes on disk of their running downloads. Subtitles and thumbnails are not counted.

- `POST /uploads` with size S: `used + S > storageBytes` → `413 quota_exceeded`. The
  per-file cap is `min(SAMEFRAME_MAX_UPLOAD_MB, storageBytes − used)`.
- `POST /downloads`: `used ≥ storageBytes` → `413 quota_exceeded`. The job is started with
  a size cap of `min(SAMEFRAME_MAX_DOWNLOAD_MB, storageBytes − used)` and is failed with
  "This download does not fit in your storage" when it grows past it. At most 2 unfinished
  jobs per user → `409`.
- Processing and conversion may change a file's size; the final size is what counts, and a
  user pushed over the limit that way keeps the file. An upload that was opened while the
  plan was active may be completed after it ended.

### 5.2 Seats

`capacity` of a room = the owner's `maxViewers` (demo rooms: the site's demo seats; private
mode and admin-owned rooms: `null`, unlimited). A seat is one **person** (any number of tabs)
connected to the room; admins and the room owner never wait for a seat and are not refused,
but the owner counts.

A WebSocket upgrade that would exceed the capacity is refused with `403 room_full`;
`GET /rooms/:id` and `GET /guest/:token` report `full` so the UI can say it before trying.

### 5.3 Rooms, calls, lists

- `POST /rooms` with as many owned rooms as `maxRooms` (demo rooms not counted) → `403
  limit_reached`.
- Calls: when the owner's plan has no `calls`, `RoomInfo.calls` is false, nobody's effective
  `call` permission is true and `rtc.*` messages are refused.
- `listed` does nothing in production mode: the setting is forced off and `GET /rooms` returns
  `listed: []`.
- Ownership can be transferred only to somebody whose plan has room for one more room
  (active plan, fewer owned rooms than `maxRooms`); demo rooms cannot be transferred.
- What a plan does not allow answers `402 plan_required` — creating a room, uploading or
  downloading without an active plan or with a plan that lacks it — so the UI can offer the
  plans. `403 limit_reached` is for a plan that allows the thing but is used up.

### 5.4 Library privacy

- Production: every user has their own library. Folders belong to a user; sibling names are
  unique per owner. All library, folder, upload, download and subtitle endpoints act only
  on the caller's own items (`404` for anybody else's, admins included in the library
  views; admins manage users' storage by deleting the user or from the admin usage list).
  Only your own files can be added to a room. Library events (`file`, `file.removed`,
  `folder`) go to the owner only.
- **Both modes**, because of guests: `stream`, `thumb`, `download` and subtitle bytes of a
  file are served to (a) its owner and admins, (b) in private mode any account that is not
  a guest, (c) anyone connected to a room that is playing or has queued that file.
  `download` (attachment) is never served on ground (c) alone. A refusal answers `404`.
  Because of this rule `RoomInfo.nowPlaying.thumbnail` is `null` for a library file when
  the reader could not load it (production mode: anyone but the room's owner and admins).

---

## 6. Demo

The operator sets one demo medium: a link (anything `POST /media/resolve` accepts as
YouTube, direct or HLS) or one of the admin's library files. While it is set and enabled,
every signed-in account can open a **demo room**:

- `POST /demo` returns the caller's demo room, creating it if needed (one per user; a
  demo room older than 24 hours is replaced).
- A demo room is a normal room owned by the user with `RoomInfo.demo = true`: the demo
  medium is loaded and paused at 0, the queue is locked (`queue` permission is false for
  everyone, `add`/`queue.*` commands are refused), calls are off, `guestAccess` cannot be
  switched on, the name is fixed ("Demo room"), capacity is the site's `demo.seats`
  (1–10, default 2) so one friend with an account can be invited to see the sync.
- Play, pause, seek, rate, chat and reactions work as everywhere.
- Demo rooms do not count towards `maxRooms`, are never suspended, are not listed, and are
  deleted 24 hours after creation or when the demo is switched off or changed.

---

## 7. Orders and payments

```ts
type OrderProvider = "free" | "manual" | "voucher" | "stripe" | "admin";

type Order = {
  id: string;
  planId: string | null;
  planName: string;
  amountMinor: number;
  currency: string;
  periodDays: number;
  provider: OrderProvider;
  status: "pending" | "paid" | "cancelled";
  reference: string | null;     // manual: what the buyer typed (≤ 200); voucher: the code;
                                // stripe: the Checkout Session id
  note: string | null;          // admin only (≤ 500)
  createdAt: number;
  paidAt: number | null;
  user?: UserRef & { username: string; email: string | null };   // admin responses only
};
```

An order becomes `paid` exactly once; that moment applies the subscription (§4.2) in the
same database transaction. Marking a paid order paid again does nothing.

### 7.1 Free plans

`priceMinor = 0`: `POST /billing/orders` returns an order that is already `paid`
(`provider: "free"`). A user can take a free plan again only after it has expired (a
free plan that never expires is therefore taken once).

### 7.2 Manual payments

On when `manualPayments` is set (default on). `POST /billing/orders` returns a `pending`
order. The UI shows the operator's `paymentInstructions` and lets the buyer attach a
reference (a transaction id, a name). The operator sees it under Admin → Orders and marks
it paid or cancels it. A user has at most one pending order: creating another cancels the
previous one. Pending orders older than 14 days are cancelled by the hourly task.

### 7.3 Vouchers

```ts
type Voucher = { code: string; planId: string | null; planName: string;
                 periodDays: number | null;   // null = the plan's period
                 maxUses: number; uses: number; expiresAt: number | null;
                 note: string | null; createdAt: number };
```

Codes are 16 characters from `ABCDEFGHJKMNPQRSTUVWXYZ23456789`, shown as `XXXX-XXXX-XXXX-XXXX`;
input is accepted with or without dashes, in any case. `POST /billing/redeem` creates a
`paid` order (`provider: "voucher"`, `amountMinor: 0`) and applies the subscription. A user
can redeem one code only once. Wrong, used-up and expired codes all answer `404` with the
same message. Limit: 10 attempts per user per 10 minutes → `429`.

### 7.4 Stripe (optional)

Active when both Stripe variables and `SAMEFRAME_PUBLIC_URL` are set (Stripe needs
absolute return addresses), for plans whose price is above 0. Written from Stripe's
documentation and tested against a stand-in; verify it with a Stripe test key before
taking money.

`POST /billing/orders {provider:"stripe"}` creates a `pending` order and a Checkout Session
in `payment` mode — one line item built from the plan's price and currency, named
`"{siteName} — {planName}"`; `client_reference_id` = the order id; the buyer's e-mail;
success URL `{public}/billing?paid={orderId}`, cancel URL
`{public}/billing?cancelled={orderId}` — stores the session id as the order's `reference`
and returns its `checkoutUrl`. If Stripe refuses (`502 bad_gateway`) or cannot be reached
(`503 unavailable`) the order is cancelled and the buyer sees "The payment provider did
not answer. Try again."; Stripe's own message goes to the log only.

`POST /billing/stripe/webhook` (no session, exempt from the `Origin` rule, body up to
512 KiB) verifies the `Stripe-Signature` header (HMAC-SHA256 over `{t}.{body}`, 5 minutes
tolerance, constant-time comparison; `400` when it fails) and handles four events:
`checkout.session.completed` and `checkout.session.async_payment_succeeded` with
`payment_status: "paid"` mark the order paid when the session id, amount and currency
match the order; `checkout.session.expired` and `checkout.session.async_payment_failed`
cancel it. Everything else, and everything that matches no pending order, is answered
`200` and changes nothing. A payment that arrives for an order cancelled in the meantime
is logged as a warning for the operator to refund or grant by hand. The webhook is the
only thing that marks a Stripe order paid; the return URL only makes the page poll.

`priceMinor` goes to Stripe unchanged as `unit_amount`, so it must be in Stripe's smallest
unit for the currency (see Stripe's currency page for zero-decimal and special-case
currencies and for minimum charge amounts).

### 7.5 Admin grant

`POST /admin/users/:id/subscription {planId, expiresAt?}` records a `paid` order with
`provider: "admin"`, `amountMinor: 0` and sets the subscription exactly as given
(`expiresAt` omitted → the plan's period from now). `planId: null` ends the subscription
now.

---

## 8. Site settings

Stored as one JSON document; `PATCH` merges. Both modes (private mode uses `siteName` and
`guestLinks` only).

```ts
type SiteSettings = {
  siteName: string;             // 1–40, default "Sameframe"; wordmark, titles, e-mails
  tagline: string;              // ≤ 120; default "Watch together, in sync."
  heroTitle: string;            // ≤ 80; "" = built-in copy
  heroText: string;             // ≤ 300; "" = built-in copy
  showGithub: boolean;          // default true: the open-source section of the landing page
  contact: string;              // ≤ 200; an address, a link or a sentence; footer and billing
  signupOpen: boolean;          // default true
  manualPayments: boolean;      // default true
  paymentInstructions: string;  // ≤ 2000, plain text
  demo: { enabled: boolean;
          media: { kind: "url"; url: string } | { kind: "file"; fileId: string } | null;
          seats: number };      // 1–10, default 2
  terms: string;                // ≤ 50 000, plain text; "" = no page
  privacy: string;              // ≤ 50 000, plain text; "" = no page
  guestLinks: boolean;          // private mode: room owners may use public links; default false
};

type SiteInfo = {               // GET /site — public
  mode: "private" | "production";
  edition: "production";        // which build this is; absent on a self-hosted server
  version: string;
  passwordMinLength: number;
  siteName: string; tagline: string; heroTitle: string; heroText: string;
  showGithub: boolean; githubUrl: "https://github.com/m2hs4n/Sameframe";
  contact: string;
  signupOpen: boolean;          // false in private mode
  demo: boolean;                // a demo is set and enabled
  hasTerms: boolean; hasPrivacy: boolean;
  payments: { manual: boolean; stripe: boolean };
  plans: Plan[];                // visible plans by sort, then price; [] in private mode
  guestLinks: boolean;          // private mode: the site setting; production mode: true
};
```

All settings text is plain text and is rendered as text. Legal pages keep line breaks and
turn nothing into markup.

---

## 9. Data model (migration `0005_production.sql`)

```
users          + email TEXT NULL (unique, nocase, where not null)
               + guest_room_id TEXT NULL →rooms ON DELETE CASCADE
rooms          + guest_access INTEGER NOT NULL DEFAULT 0
               + guest_token TEXT NULL (unique)
               + demo INTEGER NOT NULL DEFAULT 0
folders        + owner_id TEXT NULL →users ON DELETE CASCADE   (NULL = the shared library)
               sibling-name index becomes unique per (owner, parent, name)
settings       key TEXT pk, value TEXT (JSON)                  one row: key 'site'
plans          the fields of Plan (perks as JSON)
subscriptions  user_id pk →users ON DELETE CASCADE, plan_id →plans ON DELETE SET NULL,
               plan_name, storage_bytes, max_viewers, max_rooms, downloads, calls,
               public_links, started_at, expires_at NULL
orders         id pk, user_id →users ON DELETE SET NULL, plan_id →plans ON DELETE SET NULL,
               plan_name, amount_minor, currency, period_days, provider, status, reference,
               note, created_at, paid_at            index (user_id, created_at), (status)
vouchers       code pk, plan_id →plans ON DELETE SET NULL, plan_name, period_days NULL,
               max_uses, uses, expires_at NULL, note, created_by, created_at
voucher_uses   code →vouchers ON DELETE CASCADE, user_id →users ON DELETE CASCADE, used_at
               pk (code, user_id)
```

An existing 0.1 database must migrate without loss: folders keep `owner_id NULL`. When a
database that has shared folders or files is started in production mode, they stay visible to
admins only (the admin's own library is "files I own plus the shared ones").

---

## 10. API

Conventions as in `PROTOCOL.md`. New error codes: `plan_required` 402, `quota_exceeded`
413, `limit_reached` 403, `room_full` 403, `signup_closed` 403, `bad_gateway` 502.

### 10.1 Changed shapes

```ts
type User       += { email: string | null;      // own user and admin responses, else null
                     guest: boolean;
                     guestRoomId: string | null }; // own user only: the room a guest belongs to
type UserRef    += { guest: boolean };
type RoomSettings += { guestAccess: boolean };
type RoomInfo   += { capacity: number | null;   // seats; null = unlimited
                     demo: boolean;
                     suspended: boolean;
                     calls: boolean;            // calls are available in this room
                     guestLink: string | null }; // "/g/{token}" — owner and admins only, when on
```

`GET /meta` gains `mode` and `edition` (`"production"`, a constant of this edition; a server
that sends none is the self-hosted edition).
`PATCH /auth/me` accepts `{ email, password }` together: a new address needs the current
password (`400 wrong_password`), `409` when taken. `GET /rooms/:id` gains `full: boolean`.
`kicked.reason` gains `"guest_access_off"`. `POST /auth/login` accepts an e-mail address in `username`.
`PATCH /rooms/:id` with `settings.guestAccess: true` when not allowed → `403 forbidden`
(`402 plan_required` when a plan without `publicLinks` is the reason).

### 10.2 Public

| Method | Path | Body | Result |
|---|---|---|---|
| GET | `/site` | – | `SiteInfo` |
| GET | `/site/legal/:doc` | `doc` = `terms` \| `privacy` | `{ text }`; `404` when empty |
| POST | `/auth/signup` | `{ username, email, password, displayName? }` | `{ user }` + cookie, `201`. Production only (`404` in private mode). `403 signup_closed`; `409` when the username or the address is taken — the error object carries `field: "username" \| "email"` next to `code` and `message`; `429`. |
| GET | `/guest/:token` | – | `{ room: { id, name, owner: UserRef, online, capacity }, full }`; `404` for an unknown token or a room without guest access; `402 plan_required` when the room is suspended |
| POST | `/guest/:token` | `{ displayName }` (1–40) | `{ user, roomId }` + cookie, `201`. `403 room_full`, `403 forbidden` when the room is locked, `402` when suspended, `429`. With an account session, or as a guest of this room already: `200` with that user, nothing created. A guest of another room is replaced. |
| POST | `/billing/stripe/webhook` | Stripe event | `200` |

`SiteInfo.guestLinks` tells the UI whether to offer the public link to room owners: the site
setting in private mode, always `true` in production mode, where the owner's plan decides.

### 10.3 Account and billing (signed in, not a guest)

| Method | Path | Body | Result |
|---|---|---|---|
| GET | `/account` | – | `Account` |
| POST | `/account/delete` | `{ password }` | `204`, cookie cleared. Wrong password → `400 wrong_password`. The last admin cannot delete themselves. |
| GET | `/billing/orders` | – | `{ orders: Order[] }` own, newest first, max 50 |
| GET | `/billing/orders/:id` | – | `{ order }` — own order (the page polls this after a card payment) |
| POST | `/billing/orders` | `{ planId, provider?: "manual" \| "stripe" }` | `{ order, checkoutUrl?: string }` `201`. Default provider: stripe when active, else manual. `404` plan unknown or not visible; `409` free plan already taken and still active; `400` provider not available. |
| PATCH | `/billing/orders/:id` | `{ reference }` | `{ order }` — own pending manual order |
| POST | `/billing/orders/:id/cancel` | – | `{ order }` — own pending order |
| POST | `/billing/redeem` | `{ code }` | `{ order, account: Account }` |
| POST | `/demo` | – | `{ roomId }`; `404` when no demo is set |
| POST | `/rooms/:id/guest-link/reset` | – | `{ room: RoomInfo }` — owner/admin; removes the room's guests |

```ts
type Account = {
  email: string | null;
  subscription: Subscription | null;   // the last one, also when expired; null = never had one
  limits: Limits | null;               // what applies now; null = unlimited (private mode, admins)
                                       // no active plan in production mode: all zero / false
  usage: { storageBytes: number; rooms: number };
  paymentInstructions: string;         // the operator's text for manual payments; "" when
                                       // manual payments are off or in private mode
};
```

`GET /account` works in private mode too (`subscription: null, limits: null`).
All other billing endpoints answer `404` in private mode.

### 10.4 Admin

| Method | Path | Body | Result |
|---|---|---|---|
| GET | `/admin/site` | – | `{ settings: SiteSettings }` |
| PATCH | `/admin/site` | partial `SiteSettings` | `{ settings }`. Validation errors → `400` naming the field. `demo.media.url` must resolve to youtube / direct / hls; `demo.media.fileId` must be a ready file owned by an admin. |
| GET | `/admin/plans` | – | `{ plans: Plan[] }` all, with `subscribers` |
| POST | `/admin/plans` | `Plan` without `id`, `createdAt` | `{ plan }` `201` |
| PATCH | `/admin/plans/:id` | partial | `{ plan }` |
| DELETE | `/admin/plans/:id` | – | `204`; `409` while it has active subscribers |
| GET | `/admin/orders` | `?status=`, `?q=` (username, e-mail, reference, order id) | `{ orders: Order[] }` newest first, max 200, with `user` |
| POST | `/admin/orders/:id/paid` | `{ note? }` | `{ order }` |
| POST | `/admin/orders/:id/cancel` | `{ note? }` | `{ order }` — pending only |
| GET | `/admin/vouchers` | – | `{ vouchers: Voucher[] }` newest first |
| POST | `/admin/vouchers` | `{ planId, count? (1–500, default 1), maxUses? (default 1), periodDays?, expiresInDays?, note? }` | `{ vouchers: Voucher[] }` `201` |
| DELETE | `/admin/vouchers/:code` | – | `204` |
| POST | `/admin/users/:id/subscription` | `{ planId: string \| null, expiresAt?: number \| null }` | `{ user }` |

Admin responses that carry a user (`GET/POST /admin/users`, `PATCH /admin/users/:id`,
`POST /admin/users/:id/subscription`) use `AdminUser = User & { subscription: Subscription |
null; storageBytes: number }` with `email` filled in; guests are left out of the list.
`POST /admin/users` and `PATCH /admin/users/:id` accept `email` (`null` clears it in
private mode; accounts in production mode always have one).
`GET /admin/stats` gains `mode`, `publicUrl` (boolean: `SAMEFRAME_PUBLIC_URL` is set), `subscribers`, `pendingOrders`, `guests`, and
`revenue: { currency, last30Minor, totalMinor }[]` (paid orders, grouped by currency).
Validation errors (`400`) of `PATCH /admin/site`, `POST/PATCH /admin/plans` and
`POST /admin/vouchers` carry `error.field`: the JSON field name, dotted for nested ones
(`demo.seats`). A plan or voucher body that is not of the documented JSON types is refused
without it.
All plan / order / voucher endpoints answer `404` in private mode; `/admin/site` works in
both.

---

## 11. Security notes

- Sign-up, guest join, redeem and login are rate limited as stated; all bodies on public
  endpoints are capped at 8 KiB.
- Guest sessions are deny-by-default (§3.3); the allowlist lives in one place and has a
  test that walks every route.
- Library privacy (§5.4) is enforced in the queries (`owner_id = ?`), not by filtering
  afterwards; a test signs in as a second user and tries every library, upload, download
  and subtitle endpoint with the first user's ids.
- Order → subscription is one transaction; "paid" is idempotent; the Stripe webhook
  compares signatures in constant time and ignores events it cannot match to a pending
  order.
- Plain text everywhere: settings, plan texts, references and notes are never rendered as
  HTML.
- Server-side downloads make the server fetch URLs for strangers in production mode. The
  private-address check stays on; the operator should keep `downloads` for plans they
  trust, and the deployment guide says to isolate the container's network.

---

## 12. UI

Tokens, components and tone as in `DESIGN.md`. Dark is the default; every page works at
360 px. No external fonts, scripts or images (the CSP does not allow them).

### 12.1 Landing page · `/` (production, signed out)

A signed-in visitor goes to the dashboard instead. One page, no blog, no carousel.

1. **Bar**: wordmark (mark + `siteName`), links "How it works", "Pricing", "Sign in", and
   a primary button "Get started" (→ `/signup`; hidden when sign-up is closed).
2. **Hero**: headline (`heroTitle`, built-in: "Watch together. Same frame, every screen."),
   one paragraph (`heroText`, built-in: two sentences on what it does), buttons "Get
   started" and "See pricing". Beside it (below it on phones) a drawn illustration, not a
   screenshot: two player frames — a laptop and a phone — showing the same picture with one
   shared progress bar and an "In sync · 4 ms" pill; a soft accent glow behind. Built from
   HTML/CSS/SVG so it stays sharp and themeable; the progress bar moves slowly unless the
   visitor prefers reduced motion.
3. **How it works**: three numbered steps — make a room, add a film or a link, share the
   link.
4. **Features**: six cards with an icon, a title and one sentence — in sync to the frame;
   YouTube, links and your own files; voice and video while you watch; subtitles for each
   viewer; a public link, no account needed for friends; you decide who controls playback.
5. **Pricing** (`#pricing`): one card per visible plan — name, price with period ("$5 / 30
   days", "Free", "once" when it never expires), description, generated lines (storage or
   "Streaming only", "Up to N people in a room", "N rooms", then downloads / calls / public
   link when included) followed by the plan's `perks`, and a button ("Get started", or
   "Start free"). The highlighted plan has the accent border and a "Most popular" tag. No
   visible plans → the section is left out. Prices are formatted with `Intl.NumberFormat`
   for the plan's currency.
6. **Try it**: when a demo is set — one line and a button "Try the demo" (→ sign-up, then
   the demo room).
7. **Questions**: four short ones as a disclosure list (do my friends need an account; what
   can I play; where are my files; how do I pay).
8. **Open source** (when `showGithub`): one calm band — "Sameframe is open source. Run it
   on your own server for free." and a button "View on GitHub" to `githubUrl` (opens in a
   new tab, `rel="noopener"`).
9. **Footer**: `siteName`, `contact`, links to Terms and Privacy when they exist.

### 12.2 Account pages

- **Sign up** · `/signup`: username, e-mail, password (show/hide, the minimum from
  `/site`), "Create account"; a line with links to the terms and privacy pages when they
  exist; "Already have an account? Sign in". Closed sign-up → a short notice instead of the
  form. After success: the demo room when the visitor came from "Try the demo", else
  `/billing`.
- **Sign in** · `/login`: gains "Create account" in production mode; the field is labelled
  "Username or e-mail".
- **Terms / Privacy** · `/terms`, `/privacy`: the text, readable line length, a back link.
- **Guest join** · `/g/[token]`: the room's name and who invites, a name field, "Join". A
  full room, a dead link: a clear sentence and nothing to fill in.

### 12.3 Signed in

- **Navigation** (production): Rooms, Library, Downloads (only when allowed), Plans (the
  billing page). Admins also see Admin.
- **Rooms** · `/`: without an active plan the page opens with a card — "You are on no
  plan" (or "Your plan ended on …"), "See plans", and "Try the demo" when there is one —
  above the rooms the user has visited. With a plan: as before, plus "2 of 3 rooms" next to
  the button; the button explains itself when the limit is reached. Suspended rooms are
  dimmed with "Plan ended — renew to reopen".
- **Plans** · `/billing`: the current plan (name, what it includes, when it ends, a storage
  bar "1.2 GB of 2 GB" and rooms "2 of 3"); the plan cards from the landing page with
  "Current plan" / "Renew" / "Switch" (a switch warns that the time left is not carried
  over); a pending order as a prominent card with the payment instructions, the amount, a
  field for the reference, "I have paid" (saves the reference) and "Cancel order"; "Have a
  code?" with one field; past orders as a compact list. `?paid=` shows "Waiting for the
  payment to arrive…" and polls the order for up to a minute.
- **Library**: a storage bar in the header; when nothing can be added, the upload button is
  disabled with the reason and a link to Plans. Without storage in the plan the page says
  "Your plan is streaming only" with the same link.
- **Settings**: shows the e-mail address; "Delete my account" at the bottom behind a
  confirmation that asks for the password.

### 12.4 Room

- **Share** (owner): the invite popover gains "Public link — anyone with it can join
  without an account" with a switch, the link with a copy button and "Reset link". Not in
  the plan → the switch is disabled and says which plans include it.
- **Seats**: the people count reads "3 / 5" when the room has a capacity.
- **Guests** carry a small "Guest" tag in the people list and strip; they start without
  control and queue rights, which the owner can grant as usual.
- **Full / suspended / plan needed**: full-page states like "kicked" — "This room is full
  (5 of 5)", "This room is paused until its owner renews their plan", each with one way
  out.
- **Demo room**: a slim banner "Demo room — one film, up to N people" with "See plans"; the
  add-media bar and the queue's add controls are not shown.

### 12.5 Admin

New tabs next to the existing ones; in production mode "Overview" starts with a setup checklist
(public URL set · at least one visible plan · payment instructions or Stripe · demo set ·
terms and privacy written), each line linking to where it is fixed.

- **Plans**: a table (name, price / period, storage, people, rooms, extras, subscribers,
  visible) with an editor in a dialog; price is typed in major units and converted with
  the currency's digits; storage in GB with "No storage" as a choice.
- **Orders**: filter by status, search; each row has the buyer, plan, amount, provider,
  reference, age; "Mark paid" and "Cancel" on pending rows, with an optional note. Pending
  count as a badge on the tab.
- **Codes**: generate (plan, how many, uses each, optional period and expiry, note), list
  with uses, copy one, copy all new ones, delete.
- **Site**: name and texts, sign-up open, manual payments and instructions, demo (a link
  field or "choose from my library", seats), terms, privacy, GitHub section; in private
  mode only the name and "Allow public room links".
- **Users**: gains e-mail, plan and storage columns and "Set plan…" (plan, end date or
  "plan's period", or "No plan").
