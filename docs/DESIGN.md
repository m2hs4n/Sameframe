# Sameframe — UI design

The interface spec for `web/`. Dark, calm, cinema-like: the video is the brightest thing on
screen and the chrome stays out of its way. One warm accent (marquee amber). Dense where
people work (library, admin), spacious where they watch (room).

The landing page, sign-up, plans, the admin shop, guest join and the room's public-link,
seat and demo states are specified in [PRODUCTION.md](PRODUCTION.md) §12.

---

## 1. Principles

1. **Content first.** In a room, the player gets every pixel it can. Nothing animates,
   blinks or shifts layout while media plays.
2. **Instant feedback.** Controls act optimistically; the server confirms. No spinner for
   anything that takes < 300 ms. Skeletons, not spinners, for lists.
3. **Phone is not an afterthought.** Every screen is designed at 360 px first. Touch targets
   ≥ 44 px. No hover-only functionality.
4. **Permission-aware.** A control you may not use is visibly disabled with a short reason
   ("Only people with player control can seek"), never hidden without explanation, never a
   silent no-op.
5. **Accessible.** Keyboard reachable, visible focus ring, WCAG AA contrast, ARIA labels on
   icon buttons, `prefers-reduced-motion` respected.

---

## 2. Tokens

CSS custom properties on `:root`, themed by `data-theme="dark" | "light"` on `<html>`.
Default: dark. A toggle in the user menu offers Dark / Light / System, saved in
`localStorage`. Tailwind v4 maps these in `@theme` so utilities such as `bg-surface`,
`text-muted`, `border-line` exist. No raw hex values in components.

| Token | Dark | Light | Use |
|---|---|---|---|
| `--bg` | `#0b0c0f` | `#f6f6f4` | page background |
| `--surface` | `#13151a` | `#ffffff` | cards, sidebar, sheets |
| `--surface-2` | `#1a1d24` | `#efefec` | inputs, hover, nested surfaces |
| `--surface-3` | `#232732` | `#e4e4df` | pressed, selected |
| `--line` | `#272b36` | `#deded8` | borders, dividers |
| `--text` | `#eceef3` | `#16181d` | primary text |
| `--muted` | `#9aa1b1` | `#5c6270` | secondary text |
| `--faint` | `#6b7282` | `#8a909c` | placeholders, disabled |
| `--accent` | `#ffb224` | `#c97a00` | primary actions, progress, focus |
| `--accent-ink` | `#1a1200` | `#ffffff` | text on accent |
| `--accent-soft` | `rgba(255,178,36,.14)` | `rgba(201,122,0,.12)` | tinted backgrounds |
| `--ok` | `#3dd68c` | `#18794e` | in sync, success |
| `--warn` | `#f5a524` | `#ad5700` | buffering, warnings |
| `--danger` | `#ff6369` | `#cd2b31` | destructive, errors |
| `--info` | `#6aa8ff` | `#0b68cb` | links, info |

The player area is always black (`#000`) in both themes.

- **Type**: system UI stack (`ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto,
  …`) — no web-font download. Mono stack for codes and timestamps. Sizes: 12 / 13 / 14
  (base) / 16 / 20 / 24 / 32. Weights 400 / 500 / 600. Tabular numerals for times and sizes.
- **Radius**: 8 px controls, 12 px cards, 16 px sheets/modals, full for avatars and pills.
- **Spacing**: 4 px grid.
- **Elevation**: borders, not shadows. A single soft shadow only on floating layers
  (menus, modals, toasts).
- **Motion**: 120–180 ms `ease-out` for hover/press/open. No motion > 250 ms. None when
  `prefers-reduced-motion`.
- **Focus**: 2 px `--accent` outline, 2 px offset, on `:focus-visible` only.
- **Breakpoints**: `sm 640`, `md 768`, `lg 1024`, `xl 1280`. Heights use `dvh`. Respect
  `env(safe-area-inset-*)`.

---

## 3. Components (`web/src/lib/ui/`)

Build these once and use them everywhere; pages must not restyle primitives ad hoc.

`Button` (variants: primary / secondary / ghost / danger; sizes sm / md; loading state;
icon-only with required `aria-label`) · `Input`, `Textarea`, `Select`, `Checkbox`,
`Switch` · `Field` (label + control + hint/error) · `Modal` (focus trap, Esc, becomes a
bottom sheet below `sm`) · `Menu` (dropdown; becomes an action sheet below `sm`) ·
`Tabs` · `Tooltip` · `Toasts` (bottom-centre on phones, bottom-right on desktop, max 3) ·
`Avatar` (initials on the user's `avatarColor`) and `AvatarStack` · `Badge` · `Progress`
(bar) · `Skeleton` · `EmptyState` (icon, one sentence, one action) · `ConfirmDialog`
(destructive actions name the thing being destroyed) · `Slider` (used by the player).

Use an accessible headless primitive library for dialog / menu / tooltip behaviour rather
than hand-rolling focus management. Icons: Lucide, 18 px in controls, 1.75 stroke.

---

## 4. App shell

Signed-in pages other than the room share one shell.

- **Desktop (≥ `md`)**: 56 px top bar — wordmark "Sameframe" left; nav links `Rooms`,
  `Library`, `Downloads` (only with `canDownload`), `Admin` (admins) centre-left; user
  menu (avatar → Profile, Theme, Sign out) right. Content max-width 1200 px, 24 px gutters.
- **Phone (< `md`)**: 48 px top bar with wordmark and avatar; the nav becomes a bottom tab
  bar (icons + labels, safe-area padded).

The **room** page uses its own full-bleed layout (§6), not this shell.

---

## 5. Screens

### 5.1 Sign in · `/login`

Centred card, 360 px: wordmark, username, password (show/hide), "Sign in". Errors inline
under the form. A muted line: "Accounts are created by an administrator." No sign-up link.
After sign-in, return to the page originally requested (e.g. a room link).

### 5.2 Accept invite · `/invite/[code]`

Same card: "You've been invited to Sameframe" → username, display name, password. Invalid or
expired code → a clear dead-end message.

### 5.3 Rooms (dashboard) · `/`

- Header row: "Rooms" + primary button **New room** (hidden without `canCreateRooms`).
- Also a compact "Join by link or code" input.
- Sections: **Your rooms**, **Recently visited**, **Open rooms** (listed). Each a
  responsive card grid (1 col phone, 2 `sm`, 3 `lg`).
- **Room card**: 16:9 thumbnail of what is playing (or a quiet placeholder pattern), room
  name, owner, a live pill "● 3 watching" in `--ok` when online > 0, lock icon when locked.
  Whole card is the link. Owner sees a `⋯` menu: Rename, Settings, Delete.
- **New room** modal: name, "Show on everyone's dashboard" switch, and three defaults
  ("Members can control playback / edit the queue / chat"). Create → navigate into it.
- Empty state: "No rooms yet. Create one and send the link to your friends."

### 5.4 Library · `/library` and `/library/[folderId]`

A file manager.

- Toolbar: breadcrumbs (collapsing to `… / Parent / Current` on phones) · search field ·
  grid/list toggle · **Upload** (primary) · **New folder** · with `canDownload`:
  **Add from URL** (opens the download dialog, §5.5).
- **Grid view** (default for phones): folders first as compact tiles, then file cards with
  thumbnail, duration badge, name (2 lines max), size.
- **List view** (default for desktop): columns Name · Duration · Size · Type · Added by ·
  Added. Sortable by name / size / date.
- File badges: `Processing…` (with a shimmer), `Needs conversion` (`--warn`), `Failed`
  (`--danger`, reason in tooltip / detail).
- Row / card `⋯` menu: **Watch in room…**, Preview, Rename, Move…, Download, Convert (when
  `compat = transcode`), Delete. Actions the user may not perform are absent.
- **Watch in room…**: pick one of your rooms or "New room"; adds the file with mode `now`
  when the room is idle, else `last`, then navigates there.
- **Preview**: modal with a plain player (no sync), plus file details (codec, resolution,
  size, source URL).
- **Move…**: folder tree picker.
- Multi-select (checkboxes in list view; long-press in grid on touch) → bulk Move / Delete.
- **Upload**: button opens the file picker; the whole page is also a drop zone (dashed
  accent overlay "Drop to upload to *Folder*"). An **upload tray** docks bottom-right
  (bottom sheet on phones): per file a name, progress bar, speed, and Pause / Resume /
  Cancel; survives navigation between pages; warns before closing the tab while uploads
  run. Three files upload in parallel, chunks sequentially per file. Failures retry with
  backoff and resume from the server's offset.
- Live updates over SSE: new files appear, `processing` flips to `ready` without reload.
- Empty folder: "This folder is empty. Drop files here or use Upload."

### 5.5 Downloads · `/downloads`

- **Add download** card on top: URL field → on paste, probe and show a preview row
  (thumbnail, title, duration, site). If the probe says "not a video": inline error
  "This link doesn't contain a video." Then: target folder (picker), quality cap
  (Best / 2160p / 1440p / 1080p / 720p / 480p), and **When**: `Now` · `Later…`
  (date-time picker) · `Hold` (start manually). Primary button: "Download".
- **Jobs list** below, newest first, live over SSE. Each row: thumbnail, title (URL until
  known), status pill, progress bar with `42% · 3.1 MB/s · 2 min left`, target folder.
  Actions by state: Start now (held / scheduled), Cancel (active), Retry (failed /
  cancelled), Open in library / Watch in room (completed), Remove.
- Scheduled jobs show "Starts today 23:30". Failed jobs show the error text, selectable.

### 5.6 Admin · `/admin`

Tabs: **Users** · **Invites** · **System**.

- **Users**: table (cards on phones): avatar, name / username, role badge, four permission
  switches inline (Create rooms · Upload · Download · Manage library) that save on toggle
  with a toast and undo, last seen, `⋯` → Edit, Reset password, Disable / Enable, Delete.
  "New user" modal: username, display name, password (with Generate + Copy), role,
  permissions.
- **Invites**: "New invite" (uses, expiry, permission presets) → shows the link with a Copy
  button. List with uses `1 / 5`, expiry, Revoke.
- **System**: storage bar (library size, free disk), counts, versions of Sameframe, ffmpeg,
  yt-dlp.

### 5.7 Profile · `/settings`

Display name, avatar colour (12 swatches), theme, change password, sign out.

---

## 6. The room · `/room/[id]`

Full-bleed, no app shell, no page scroll on desktop.

### 6.1 Desktop (≥ `lg`)

```
┌──────────────────────────────────────────────────────────────┬─────────────────────────┐
│ ← Sameframe   Movie night ✎        ⟳ In sync · 38 ms   ◉◉◉ +2  │ Chat  Queue 3  People 5 ⚙│
├──────────────────────────────────────────────────────────────┤─────────────────────────│
│                                                              │                         │
│                                                              │   (active tab content)  │
│                        PLAYER  (16:9, black)                 │                         │
│                                                              │                         │
│                                                              │                         │
│  ▶  ──────────●───────────────  12:04 / 1:42:10  🔊 1× ⛶     │                         │
├──────────────────────────────────────────────────────────────┤                         │
│ Now playing: Title · YouTube · added by Sam                  │                         │
│ [ Paste a link to play or queue…          ] [Library] [Add]  │ [ Message…          ➤ ] │
└──────────────────────────────────────────────────────────────┴─────────────────────────┘
```

- Grid: `minmax(0,1fr) 360px`. The sidebar collapses (button, shortcut `t`) for theatre
  mode; state is remembered.
- The player box keeps 16:9 and is limited by available height so the add-bar stays
  visible: `max-height: calc(100dvh - topbar - infobar)`; letterboxed on black.
- Top bar (48 px): back to rooms · room name (inline-editable for the owner) · **Invite**
  button (copies the room link, toast "Link copied") · sync pill · avatar stack (click →
  People tab) · user menu.
- **Sync pill**: `In sync · 38 ms` (`--ok`), `Syncing…` (`--warn`, while correcting),
  `Reconnecting…` (`--danger`, pulsing dot). Tooltip: latency, clock offset, drift.

### 6.2 Tablet (`md` … `lg`)

Player on top full width, sidebar content below it as tabs with its own scroll; add-bar
between player and tabs.

### 6.3 Phone (< `md`)

```
┌──────────────────────────┐
│ ←  Movie night   ● ◉3  ⋯ │  44 px
├──────────────────────────┤
│        PLAYER 16:9       │  sticky at top
├──────────────────────────┤
│ Chat   Queue 3  People 5 │  tabs (Settings lives in ⋯)
├──────────────────────────┤
│  scrolling tab content   │
│                          │
├──────────────────────────┤
│ [+] [ Message…       ➤ ] │  fixed, safe-area padded, rides above the keyboard
└──────────────────────────┘
```

- `[+]` opens the **Add media** bottom sheet (paste link / pick from library).
- Landscape: player fills the screen; a chat button reveals a translucent chat overlay on
  the right third.
- Layout height uses `100dvh` and `visualViewport` so the on-screen keyboard never covers
  the message field or resizes the player.

### 6.4 Player

One `Player.svelte` hosting an adapter chosen by `media.source`.

**Idle (no media)**: black box, centred: "Nothing playing" + "Paste a link below or pick
something from the library." (Without `queue` permission: "Waiting for someone to pick
something.")

**HTML5 sources (`file`, `direct`, `hls`)** — custom control bar, auto-hides after 2.5 s
of inactivity while playing (always visible when paused or on touch after a tap):

- Play/pause · seek bar (buffered ranges; hover/drag preview time bubble; drag sends one
  `seek` on release, not a stream) · current / duration · volume + mute (local only,
  persisted) · rate menu 0.5 – 2× (synced, needs `control`) · picture-in-picture ·
  fullscreen.
- Click on the video toggles play/pause (needs `control`); double-click toggles
  fullscreen. On touch: tap shows controls, double-tap left/right seeks ∓10 s.
- Shortcuts when focus is not in a text field: `Space`/`k` play-pause, `←`/`→` ∓5 s,
  `j`/`l` ∓10 s, `↑`/`↓` volume, `m` mute, `f` fullscreen, `t` theatre.
- Without `control`: transport controls are dimmed with a lock glyph and tooltip; volume,
  PiP and fullscreen still work.
- Audio: same bar under a centred cover (thumbnail or a large note glyph on
  `--surface`), title and "added by".
- Media Session API: title/artwork; play/pause/seek handlers route to room commands.

**YouTube** — the native YouTube player with its own controls (quality, captions). Under
it a slim strip shows the room's play state and the lock notice when the viewer lacks
`control`. If the embed is refused (error 101/150): an in-place message "The owner of this
video doesn't allow embedding." and, with `canDownload`, a "Download to library" button.

**Overlays (all sources)**

- *Autoplay blocked*: if `play()` is rejected, retry muted; show a prominent pill
  "🔇 Tap to unmute". If muted autoplay is rejected too: a centred button "Join playback".
- *Buffering*: small spinner in the centre after 400 ms.
- *Who did what*: transient bottom-left chip, 2 s — "Sam paused", "Ava jumped to 12:04".
- *Error*: "This media can't be played in your browser." + source-specific hint
  (`compat = transcode` → "Ask the owner to convert it in the library.").
- *Reconnecting*: a thin banner on top of the player; local playback continues.

### 6.5 Sidebar tabs

**Chat** — messages grouped by author within 3 min; avatar, name, time on hover; system
lines centred and muted. Auto-scroll only when already at the bottom; otherwise a "New
messages ↓" pill. URLs are linkified (opening in a new tab, `rel="noopener noreferrer"`);
a pasted media URL shows a small "Queue this" action for users with `queue`. Input:
multiline, Enter sends, Shift+Enter newline, disabled with a reason when `chat` is off.

**Queue** — "Now playing" card on top, then the list: thumbnail, title, duration, added
by. With `queue` permission: drag to reorder (handle; long-press on touch), per-item
Play now / Remove, header actions Skip ▸ and Clear. An inline add field mirrors the
add-bar. Empty: "Queue is empty."

**People** — online members sorted owner → moderators → members, then by name. Row:
avatar, name ("you" tag), role badge, status dot (`ready` green, `buffering` amber,
`error` red), and three small permission glyphs (control / queue / chat) lit or struck
through. For owner / moderators each row has `⋯`:

- Allow / Don't allow player control
- Allow / Don't allow queue editing
- Allow / Mute chat
- Make moderator / Remove moderator (owner)
- Transfer ownership (owner, confirm)
- Kick
- Ban (confirm)

The three permission items are also directly clickable glyphs for speed. Below the list
(owner / moderator): collapsible **Banned** section with Unban.

**Settings ⚙** (owner / admin; read-only summary for others) — room name; switches:
"Members can control playback", "Members can edit the queue", "Members can chat",
"Play the next item automatically", "Show on everyone's dashboard", "Lock room (no new
people)"; danger zone: Delete room (type-to-confirm with the room name).

### 6.6 Add media

The add-bar input (and the phone sheet) accepts a pasted URL:

1. Resolve on paste (debounced) → preview row with thumbnail, title, source badge.
2. Buttons: **Play now** (mode `now`) and **Add to queue** (mode `last`); Enter = Add to
   queue when something is playing, Play now when idle.
3. `embeddable: false` → amber hint "This looks like a web page, not a media file. It may
   not play." + **Download to library** (with `canDownload`).
4. **Library** opens a picker modal (same browsing as §5.4, compact, with search) →
   selecting a `ready` file offers Play now / Add to queue.

### 6.7 Kicked / banned / deleted

Full-page state replacing the room: "You were removed from this room." (Rejoin button) /
"You are banned from this room." / "This room no longer exists." — each with "Back to
rooms". The socket does not auto-reconnect in these cases.

---

## 7. States and copy

- Every list has: loading (skeleton), empty (EmptyState), error (message + Retry).
- Every destructive action confirms and names its object: "Delete *Holiday.mp4*? This
  can't be undone."
- Errors say what happened and what to do, in plain words; server `error.message` is shown
  as is.
- Sentence case everywhere. Buttons are verbs ("Create room", "Add to queue").
- Sizes as `1.4 GB`, durations as `1:42:10`, relative times ("3 min ago") with the
  absolute time in a tooltip.

---

## 8. Room revision 2

This section overrides §6 wherever they differ.

### 8.1 One player for every source

- The Sameframe control bar (§6.4) is used for **all** media, YouTube included. The YouTube
  embed has no controls of its own and sits under a transparent shield.
- **A click or tap on the picture never plays or pauses.** It shows the controls (and hides
  them again if they were showing). Double-click / double-tap centre: fullscreen;
  double-tap left / right on touch: ∓10 s (needs `control`).
- While paused, a large round play button sits in the centre of the picture (the only
  clickable target on the picture); without `control` it is replaced by a quiet "Paused"
  label. Play/pause is otherwise the bar button and `Space` / `k`.
- The bar auto-hides after 2.5 s while playing and the pointer is idle; it stays while
  paused or while keyboard focus is inside it. Rate menu: for YouTube only the rates
  YouTube offers. YouTube extras: a CC button when the video has captions (per viewer,
  off by default), a "Live" badge instead of the seek bar for live streams, no
  picture-in-picture.

### 8.2 People strip and call

The people watching are part of the picture, not a list hidden in a tab.

- **Desktop**: a *people strip* at the top of the sidebar, above the tabs: a wrapping row
  of tiles, one per person in the room — the camera picture when their camera is on,
  otherwise their avatar on `--surface-2`. 16:9 tiles, two per row (three per row when
  more than six), name label bottom-left, a muted-mic glyph when in the call with the
  microphone off, a 2 px `--ok` ring while speaking. People not in the call are shown
  smaller and dimmed after the callers. The strip can be collapsed to a single row of
  small avatars; its height never exceeds 40 % of the sidebar (it scrolls).
- **Call bar** directly under the strip: before joining, one primary button **Join call**
  with two small toggles (mic on / camera off by default) so people choose how they enter;
  in the call: microphone, camera, a `⋯` menu (microphone / camera / speaker device, call
  volume slider) and a red leave button. Icons only, with tooltips and `aria-pressed`.
- **Phone**: the strip is one horizontally scrolling row of 56 px round tiles between the
  player and the tabs; tapping a tile enlarges it in a sheet. The call bar is a compact
  pill at the right end of that row. Landscape / fullscreen: tiles float as small bubbles
  along the right edge of the picture and can be hidden.
- Tile menu (click): per-person volume, "Mute for me"; for owner / moderators the
  moderation items from §6.5, plus **Allow / Don't allow mic and camera**.
- Permission glyphs in the People tab gain a fourth one (call).
- States: asking for permission ("Allow microphone access in your browser"), denied (how to
  re-enable), no device, call full, connecting to a person (spinner on the tile), failed to
  connect to a person (retry on the tile; hint about TURN for the admin), and **insecure
  origin** ("Calls need HTTPS. Ask the admin to put Sameframe behind HTTPS.") shown instead
  of the Join button.
- Your own tile is mirrored, labelled "You", and never plays your own audio.
- The film's volume and the call volume are separate sliders.

### 8.3 Reactions

A row of eight emoji (👍 ❤️ 😂 😮 😢 👏 🔥 🎉) opens from a smiley button in the control bar
and next to the chat field. A reaction floats up over the right side of the picture for
2 s with the sender's avatar, for everyone. No chat line. Disabled with a reason when
`chat` is off; reduced-motion: fades in place.

### 8.4 As built

- The header avatar stack is shown only in theatre mode; elsewhere the people strip
  replaces it. Call bubbles appear in fullscreen, phone landscape and desktop theatre mode
  and can be hidden.
- Insecure origin, denied permission, missing or busy device: a status line with the
  explanation takes the place of the Join button. If only the camera fails, the person
  joins with the microphone and is told so.
- Menus that would be cramped on a phone (devices, reactions, person panel) are popovers
  on desktop and bottom sheets below `sm` (`Popover` primitive).
- Touch targets in the call pill and reaction row are a fixed 44 px.
- Where the browser cannot put the player in fullscreen (iPhone Safari), the fullscreen
  button fills the window instead (safe-area aware; Esc, back or the button exits).
- Reactions appear only from the server's broadcast, show for 2 s, at most 16 at once.
- Layers: page content ≤ `z-30`, scrims `z-40`, menus / sheets / popovers `z-50`, the
  window-filling player `z-60`. Portaled panels mount into the player while it is
  fullscreen or fills the window, so they are never hidden behind it. Esc closes an open
  menu before it leaves the window-filling mode.
- A mic / camera toggle shows a busy state while the browser prompt is open; clicking it
  again cancels the request.

### 8.5 General

Take the freedom to improve any room interaction that feels clumsy once it is real, as
long as the principles in §1 hold; explain such changes in the hand-over.

---

## 9. Revision 3

Overrides earlier sections where they differ.

### 9.1 YouTube: two players, the viewer chooses

- **YouTube's own player is the default.** The embed shows YouTube's controls; Sameframe's
  overlay bar, centre button and shield are not rendered. Viewers get YouTube's quality,
  subtitles, audio track and speed menus.
- A slim **player strip** sits directly under the picture for YouTube in this mode (it is
  part of the "Now playing" row on desktop): sync status, reactions button, Sameframe's
  fullscreen (keeps call bubbles and reactions visible; YouTube's own fullscreen button
  also works but shows the bare video), and the mode switch.
- **Mode switch**: a small menu button labelled with the current mode — "YouTube controls"
  / "Sameframe controls" — with one line of explanation each ("Quality and subtitles from
  YouTube. A click on the video pauses for everyone." / "Sameframe's bar. Clicks on the
  video do nothing."). The choice is per viewer and remembered.
- Without `control`: YouTube's controls stay visible (quality and subtitles must remain
  usable), but play, pause and seek are put back at once and a quiet notice appears, at
  most once every few seconds: "Only people with control can play, pause or seek."
- Keyboard shortcuts keep working whenever focus is outside the YouTube frame.
- As built: the strip is 40 px at the bottom edge of the player area (desktop: directly
  above the "Now playing" row; phone: directly under the picture) and shows the status in
  words ("In sync", "Paused · in sync", "Syncing…", "Buffering…"), a "View only" lock
  without `control`, reactions, fullscreen (picture plus strip) and the mode menu. In
  Sameframe's bar the mode switch is a sliders button. The no-control notice sits top-left
  under YouTube's title, two lines at most.

### 9.2 Subtitles

- **CC button** in the control bar for HTML5 sources (hidden for audio). It opens a menu
  (bottom sheet on phones):
  - "Off", then the film's tracks ("English", "فارسی", …; language name in its own
    language, origin as a small hint when two labels collide). The current one is checked.
  - "Open a file from this device…" — for this viewer only, not saved.
  - "Add to this film…" when the viewer may edit the file — saved for everyone.
  - "Options": text size (S / M / L / XL), background (none / dim / solid), timing offset
    (−10 s … +10 s in 0.1 s steps, with "reset").
- `c` toggles subtitles on/off (last used track). The button shows a filled state when a
  track is on. The remembered language is applied silently to the next film.
- Subtitles are drawn by Sameframe (not the browser's default cue box): bottom-centred above
  the control bar, moving up while the bar is visible, `dir="auto"` per line so Persian,
  Arabic and Hebrew read correctly, at most ~80 % of the picture width, readable shadow.
- **Library**: the file's detail panel gets a "Subtitles" section: list (label, language,
  origin, delete, rename), "Add subtitle file" (multi-select and drag-and-drop; language
  guessed from the file name, e.g. `Film.fa.srt`), and after an upload a short preview of
  the first lines with an "Encoding" picker when the text looks wrong (common choices
  first: UTF-8, Windows-1256 Arabic/Persian, Windows-1252, Windows-1251, GBK, Shift_JIS,
  EUC-KR). A file row shows a small "CC" badge with the track count.
- New download dialog: checkbox "Also fetch subtitles" (on by default).

### 9.3 Passwords

Password fields accept whatever the server's minimum allows (default: anything non-empty).
Below 8 characters the field shows a neutral hint, never an error: "Short passwords are
easy to guess." No strength meter, no composition rules.
