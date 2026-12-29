# User guide

- [For the administrator](#for-the-administrator): first sign-in, accounts, invites,
  permissions, system
- [Rooms](#rooms): creating, inviting, what can be played, the queue
- [Moderating a room](#moderating-a-room): roles, permissions, kick and ban, settings
- [The player](#the-player): sync, controls, keyboard shortcuts, phones
- [Subtitles](#subtitles): tracks for library films, adding files, fixing the encoding,
  choosing your own
- [Calls and reactions](#calls-and-reactions): talking and seeing each other while watching,
  emoji reactions
- [Library](#library): folders, uploads, conversion
- [Downloads](#downloads): saving videos from links on the server, scheduling
- [Plans and public links](#plans-and-public-links): what a plan gives you, paying, storage
  and seats, friends without an account, the demo room, and the seller's side

## For the administrator

### First sign-in

On its first start Sameframe creates an admin account. Unless `SAMEFRAME_ADMIN_PASSWORD` was
set, the password is random and printed **once** in the server log:

```sh
docker compose logs sameframe | grep -A3 "first admin"
```

Sign in with `admin` and that password, then change it under **Profile → Change
password**. Changing your password signs out your other sessions.

### Accounts

In private mode Sameframe is a closed system: there is no public sign-up. Two global roles exist:

- **admin** — everything, in every room, plus the Admin page.
- **user** — what their permission flags allow.

Create people in **Admin → Users → New user** (username, display name, password — use
*Generate* and send it to them — role and permissions), or send them an invite link.

Passwords need at least 8 characters by default. In private mode they can be any length,
even `1234`: Sameframe only shows a quiet hint that short passwords are easy to guess. To
change the minimum everywhere a password is set (new users, resets, invites,
Profile), set `SAMEFRAME_PASSWORD_MIN_LENGTH` on the server.

| Permission | Allows | Default for new users |
|---|---|---|
| Create rooms | creating rooms | on |
| Upload | uploading files and creating folders in the library | off |
| Download | queueing server-side downloads from links | off |
| Manage library | renaming, moving and deleting *other people's* files and folders | off |

Everyone can browse the library and play its files in rooms. People can always rename,
move, delete and convert the files and folders they added themselves.

The switches in the user list save immediately. From a user's `⋯` menu you can edit them,
reset their password, **disable** the account (signs them out everywhere and closes their
room connections; they cannot sign in until re-enabled) or **delete** it. Deleting a user
deletes the rooms they own; their library files stay (without an owner). You cannot
demote, disable or delete yourself, and the last admin cannot be removed.

### Invites

**Admin → Invites → New invite** creates a link `https://<your server>/invite/<code>`
with:

- how many people may use it (1–1000),
- when it expires (up to a year; default 7 days),
- the permissions the new accounts get.

The person opening it chooses their own username, display name and password and is
signed in right away. Revoke an invite to invalidate the link.

### System

**Admin → System** shows library size, free disk, counts of users, rooms and files, and
the versions of Sameframe, ffmpeg and yt-dlp — the first place to look when downloads or
conversions misbehave.

## Rooms

### Creating and sharing

**Rooms → New room**: a name, whether it is shown on everyone's dashboard ("listed"),
and what members may do by default: control playback, edit the queue, chat, use mic and
camera. You can change all of this later.

Share the room by copying its link (the **Invite** button in the room copies it). Anyone
with an account and the link can join, unless they are banned or the room is locked. The
dashboard shows *Your rooms*, rooms you recently visited and listed rooms, with how many
people are watching right now.

### What can be played

Paste a link into the bar under the player (on a phone: the `+` button):

| You paste | It plays as |
|---|---|
| a YouTube link (watch, `youtu.be`, shorts, live, music, embed) | the YouTube player — with YouTube's own controls (quality, subtitles) or Sameframe's; each viewer chooses |
| a link to a video or audio file (`.mp4 .webm .mov .m4v .ogv .mkv`, `.mp3 .m4a .aac .ogg .opus .flac .wav …`) | Sameframe's own player, loaded by each viewer straight from that host |
| an HLS stream (`.m3u8`) | Sameframe's own player (hls.js, or native on Safari) |
| any other web page | tried as a direct link, with a warning that it probably will not play, and a **Download to library** button if you have the Download permission |

Or press **Library** and pick a file from the shared library.

Every viewer loads the media **directly** — from YouTube, from the remote host or from
the Sameframe server — at their own best quality. The server only synchronises play,
pause, position and speed, so a slow viewer does not degrade the picture for everyone.

**Play now** replaces what is playing; **Add to queue** appends. In an idle room any
choice starts playing immediately. Playback starts about 1.5 s after you choose so every
viewer has loaded the media and starts together.

### Queue

The **Queue** tab lists what plays next. With the queue permission you can drag to
reorder, play an item now, remove items, skip, clear, or stop the current item. With
**Play the next item automatically** on (the default) the room advances by itself when
an item ends.

### Chat

Messages, links (opened in a new tab) and system lines (joined, left, queued, skipped…).
A pasted media link in chat offers **Queue this** to people who may edit the queue.

## Moderating a room

### Roles

| | Owner | Moderator | Member |
|---|---|---|---|
| Control playback, edit queue, chat, use mic and camera | always | always | room default or per-person setting |
| Change member permissions, kick, ban, unban | yes | members only | — |
| Make / remove moderators, transfer ownership | yes | — | — |
| Rename, settings, lock, delete room | yes | — | — |

A global admin can do everything the owner can, in every room.

### Per-person permissions

In the **People** tab, each person shows four small icons — player control, queue,
chat, mic and camera. Click one (or use the `⋯` menu) to allow or forbid that person regardless of the
room defaults; choose the default again to make them follow the room setting. Examples:

- A movie night where only you control the player: turn off **Members can control
  playback** in Settings; give one friend control from their `⋯` menu.
- Someone spamming the chat: **Mute chat** on that person.
- Someone with a noisy microphone: **Don't allow mic and camera** takes them out of the
  call at once; they keep watching and chatting.

People without control still watch in sync; their play/pause/seek controls are shown
dimmed with a lock and an explanation.

### Kick, ban, lock

- **Kick** removes someone from the room now; they can come back with the link.
- **Ban** removes them and keeps them out. Banned people are listed under **Banned** in
  the People tab, with **Unban**.
- **Lock room** (Settings) stops new people from joining. People who were in the room
  before can still come back.
- **Delete room** (Settings → danger zone) closes it for everyone.

**Transfer ownership** makes another member the owner; you become a moderator.

## The player

### Sync

Everyone sees the same moment of the video, typically within a fraction of a second. If
your connection hiccups, Sameframe nudges your playback speed slightly or jumps to the right
spot; you do not need to do anything. The pill at the top shows the state: **In sync**
(with the latency to the server), **Syncing…**, or **Reconnecting…** (your video keeps
playing meanwhile; the room state is restored when the connection is back).

Local things are yours alone: volume and mute, fullscreen, picture-in-picture, subtitles
and, on YouTube, the quality.

### Controls

Files, links and streams use Sameframe's control bar: play/pause, seek bar (shows buffered
ranges; the jump happens when you release), time, volume, speed (0.5×–2×, shared with the
room), reactions, subtitles (**CC**, see [Subtitles](#subtitles)), picture-in-picture and
fullscreen.

A click or tap on the picture never pauses or seeks the room: it only shows or hides the
controls. While the room is paused a large **play** button sits in the middle of the
picture. Double-click for fullscreen. On touch screens double-tap the left or right third
to jump 10 s, the middle to go fullscreen.

YouTube has two players, and every viewer picks one with the switch under the video (in
Sameframe's bar: the sliders button); the choice is remembered in that browser:

- **YouTube controls** (the default) — YouTube's own player, so you get its quality,
  subtitles, audio-track and speed menus. Play, pause and seeking in it act for everyone
  who has control — including a click on the video, which pauses the room as on
  youtube.com. Without control, YouTube's menus still work, but play, pause and seek are
  put back at once with a short notice. Under the picture a slim strip shows the sync
  state, reactions, Sameframe's fullscreen (keeps call bubbles and reactions visible) and the
  switch.
- **Sameframe controls** — Sameframe's bar over the video, as for files; clicks on the video do
  nothing. The quality is YouTube's automatic choice; its **captions** button turns
  YouTube's subtitles on in your browser's language (otherwise the first track).

On an iPhone, where Safari has no real fullscreen for a page, fullscreen makes the player
fill the window instead; leave it with the button again, `Esc`, or the browser's back
gesture.

### Keyboard shortcuts

Active when the focus is not in a text field.

| Key | Action |
|---|---|
| `Space` or `k` | play / pause |
| `←` / `→` | back / forward 5 s |
| `j` / `l` | back / forward 10 s |
| `↑` / `↓` | volume up / down |
| `m` | mute |
| `f` | fullscreen |
| `c` | subtitles on / off (the last track you used) |
| `t` | theatre mode (hide the sidebar) |
| `Esc` | leave fullscreen |

### Autoplay and phones

Browsers block sound before you have interacted with a page. When that happens Sameframe
starts the video muted and shows **Tap to unmute**; if even muted playback is blocked it
shows **Join playback**. One tap fixes it for the session.

On phones the player sticks to the top, chat/queue/people are tabs below it, and in
landscape the video fills the screen. Media keys and the lock-screen controls send real
room commands (if you have player control), so locking the phone does not pause the
room.

### When something does not play

- *"The owner of this video doesn't allow embedding."* — the YouTube uploader disabled
  embedding. With the Download permission, **Download to library** saves it on the server
  so the room can play it from there.
- *"This media can't be played in your browser."* — the codec is not supported (for
  library files: ask the file's owner or an admin to **Convert** it).
- A direct `http://` link on a site served over `https://` is blocked by the browser as
  mixed content. Use an `https://` link or download it to the library.

## Subtitles

Films in the library can carry subtitle tracks. The tracks belong to the film, so everyone
can use them; which one you watch with is your own choice and nobody else sees it.

### Where tracks come from

- **From the file itself** — text subtitles inside an uploaded or downloaded video
  (SubRip, ASS/SSA, `mov_text`, WebVTT) are added automatically. Picture-based subtitles
  (Blu-ray PGS, DVD VobSub) cannot be shown by browsers and are skipped.
- **Added later** — `.srt`, `.vtt`, `.ass` or `.ssa` files, up to 5 MB each and 32 per film,
  by the film's owner, people with *Manage library*, and admins.
- **With a download** — *Also fetch subtitles* in the new-download form (on by default)
  saves the subtitles the site offers (not auto-generated ones).

### Adding files

In the **Library**, open a film and use **Add subtitle file** in its *Subtitles* section —
pick several files at once or drop them on the section. The language is read from the file
name (`Film.fa.srt` → Persian, `Film.en.forced.srt` → English). In a room you can also use
**CC → Add to this film…**; the new track appears for everyone at once. A file row in the
library shows **CC 2** when the film has two tracks.

From a track's `⋯` menu you can rename it, set its language (search, or type a tag such as
`fa` or `pt-BR`) or delete it.

### When the text looks wrong

Many subtitle files — most Persian and Arabic ones — are not saved as UTF-8 but in an older
encoding such as Windows-1256. Sameframe detects this and shows the first lines right after
you add a file. If they look like nonsense (`ÓáÇã` instead of `سلام`), pick the right
**Encoding** under the preview: Windows-1256 for Persian and Arabic, Windows-1251 for
Cyrillic, GBK or Big5 for Chinese, and so on. The track is read again at once. Very short
files are the hardest to detect; check their preview.

### Choosing subtitles

Press **CC** in the control bar (on a phone it opens a sheet) and pick a track — every
language is shown by its own name, such as *فارسی* or *Deutsch*. Persian, Arabic and Hebrew
lines are drawn right-to-left. `c` turns subtitles off and back on.

Sameframe remembers per browser what you picked for each film and your language: the next
film that has a track in that language starts with it. Choosing **Off** stops that until you
pick a track again.

**Options** in the same menu: text size (S, M, L, XL), background (none, dim, solid) and
**timing** — if the words come too early or too late, move them by −10 to +10 s in 0.1 s
steps (*Reset* goes back to 0). The timing is kept for that film only, and only for you.

**Open a file from this device…** shows an `.srt` or `.vtt` file from your own computer or
phone, for you only and only until the film changes; it is not uploaded. This also works for
direct links and streams, which have no tracks of their own. If its text looks wrong, choose
the **Encoding** that appears in the menu.

Subtitles are available for library films, links and streams, not for audio. YouTube videos
use YouTube's own subtitles (see [Controls](#controls)).

## Calls and reactions

### Joining a call

Everyone in a room can talk and see each other while watching. The people strip at the
top of the sidebar (on a phone: the row of round pictures under the player) shows who is
in the room; people in the call get a tile, the others a small chip.

Before joining choose how you enter with the **microphone** and **camera** buttons (by
default the mic is on and the camera off), then press **Join call**. The browser asks once
for permission to use them. Joining is always a click: after a reload or a new visit you
are not put back in the call automatically. If the connection to the server drops for a
moment you are, though: the strip shows **Reconnecting to call…** and you rejoin with the
same mic and camera state.

In the call:

- **Microphone** / **camera** buttons turn them on and off at any time. With the camera
  off your camera light goes out; others see your avatar.
- **⋯** chooses the microphone, camera and speaker (the speaker only where the browser
  can switch it) and sets the **call volume**: how loud the other
  people are, separately from the film's volume. Choices are remembered on this device.
- The red button leaves the call.
- Click a person's tile for a bigger picture, **Volume for you** and **Mute for me** (only
  you stop hearing them). Moderators find the person's permission and moderation actions
  there too.
- The person talking gets a green ring; a struck-out mic means they are muted.
- The arrow next to the call buttons collapses the strip to a row of small avatars.

The film always keeps its size and stays in sync; calls do not slow down playback. In
fullscreen, in theatre mode and on a phone in landscape, the people in the call float as
small round bubbles at the edge of the picture, with your mic and camera buttons; the
**×** hides them. Sound from the call keeps playing when the strip is collapsed or hidden.

**Tip:** use headphones. Otherwise the film coming out of your speakers goes into your
microphone and everyone hears it twice, slightly out of step. Echo cancellation removes
most of it, not all.

### Limits and requirements

- Up to **8 people** per call (everyone else in the room can still watch and chat). The
  picture is kept small and light (about 640×360) so a call of 8 still works on home
  connections; each person sends to every other person directly.
- Calls need **HTTPS**: browsers only give a page access to the camera and microphone on a
  secure address. On plain `http://` Sameframe shows *Calls need HTTPS* instead of the join
  button; `http://localhost` is the one exception browsers allow.
- Mic and camera are subject to the room's permission (room default **Members can use mic
  and camera** in Settings, or per person in the People tab). When it is taken away while
  you are in the call you leave it at once, with a message; the join button explains why it
  is disabled.
- If your browser blocked the microphone or camera, Sameframe says so: allow it in the site
  settings (the icon left of the address) and press Join again. Other messages explain a
  missing device or one used by another app; if only the camera fails you join with the
  microphone alone.
- When a person's tile says the connection failed, **Try again** reconnects. If it fails
  for everyone behind a strict network (some offices, mobile networks), the server needs a
  TURN relay — see the configuration docs.

### Reactions

The smiley button in the player's control bar and next to the chat field opens eight
reactions (👍 ❤️ 😂 😮 😢 👏 🔥 🎉). A reaction floats over the picture for everyone for
two seconds, with your avatar, and is not stored in the chat. You can send up to 5 every
3 seconds. Reactions follow the chat permission: someone muted in chat cannot send them.
With *reduce motion* set in the system, reactions fade in place instead of floating.

## Library

The library is one shared file manager for everyone on the server: folders, audio and
video files. Everyone can browse, preview and play; uploading needs the Upload
permission.

### Uploading

Press **Upload** or drop files anywhere on the library page. Uploads run in a tray at the
bottom of the screen, three at a time, and keep running while you move between pages.
They are resumable: pause and resume them, or if the network drops or you reload the
page, they continue from where they stopped. Abandoned uploads are cleaned up after a
day.

Only audio and video are accepted — decided by inspecting the file, not its extension.

### Processing and conversion

After an upload or download the file shows **Processing…** for a few seconds while the
server:

1. checks what it contains (codecs, duration, size);
2. makes it start fast when streamed (MP4 "fast start");
3. if the codecs are browser-friendly but the container is not (typically **MKV** with
   H.264 + AAC), repackages it as MP4 — lossless and quick;
4. creates a thumbnail.

Files whose codecs browsers cannot play (for example HEVC/H.265 video or AC-3/DTS
audio) are marked **Needs conversion**. **Convert** (in the file's `⋯` menu) transcodes
them to H.264 + AAC. This is slow and CPU-heavy, so it never happens automatically. If
it fails the original file is kept.

### Organising and using files

From a file's `⋯` menu: **Watch in room…** (adds it to one of your rooms, or a new
one), **Preview**, **Rename**, **Move…**, **Download** (to your device), **Convert**,
**Delete**. You can manage your own files and folders; Manage library lets you manage
everyone's. Deleting a folder deletes everything in it.

## Downloads

With the Download permission, the **Downloads** page lets the server fetch a video from a
link into the library — useful for videos that cannot be embedded, or to watch later
without depending on the remote site. It uses yt-dlp, so it works with YouTube and
[many other sites](https://github.com/yt-dlp/yt-dlp/blob/master/supportedsites.md).

1. Paste the link. Sameframe checks it first and shows the title and thumbnail. Links
   without a video (audio-only pages, images, playlists) are refused — downloads are
   **video only**.
2. Choose the target folder and a quality cap: Best, 2160p, 1440p, 1080p (default),
   720p or 480p. Sameframe prefers H.264 + AAC in MP4, which plays everywhere.
3. Choose **when**:
   - **Now** — starts as soon as a slot is free (by default two downloads run at once).
   - **Later…** — at a date and time you pick, e.g. at night.
   - **Hold** — waits until you press **Start now**.
4. Leave **Also fetch subtitles** on to save the subtitles the site offers with the video
   (see [Subtitles](#subtitles)). If a download with subtitles fails, it is retried once
   without them.

The list shows progress, speed and remaining time live. Active jobs can be cancelled
(partial files are removed); failed or cancelled jobs can be retried. Scheduled jobs
survive server restarts. When a job completes, the file goes through the usual
processing and appears in the chosen folder.

You see your own downloads; admins see everyone's.

If downloads fail with messages like "Sign in to confirm you're not a bot", the server
needs an updated yt-dlp or YouTube cookies — see
[CONFIGURATION.md](CONFIGURATION.md#yt-dlp-configuration-cookies-proxy).

## Plans and public links

This chapter is about sites that sell access (the production edition). On such a site
anyone can create an account; what the account may do depends on the plan it has.

### Your plan

**Plans** in the navigation shows the plan you are on, when it ends, how much storage you
have used and how many rooms you own, and the plans you can buy.

- **Without a plan** you can sign in, open the demo room and join rooms other people
  invite you to. You cannot create rooms or add files.
- **Storage** is the space for your uploads and downloads. Your library is private: nobody
  else on the site can list or open your files. A file is streamed only to the people in
  a room that is playing it. A plan without storage is *streaming only*: YouTube and
  links, no files.
- **People per room** is how many can be in one of your rooms at the same time, you
  included. The room shows it as "3 / 5". When it is full, the next person sees "This
  room is full" and can try again when somebody leaves.
- **Rooms** is how many rooms you can own.
- **Downloads**, **calls** and the **public link** are extras a plan may or may not
  include.

Every purchase buys one period. Nothing renews by itself. Buying the plan you already have
adds a period to it; buying a different plan starts that plan now, and the time left on
the old one is not carried over (the page tells you before you confirm).

### Paying

Depending on how the site is set up:

- **Free plans** start with one click.
- **Card**: you are sent to the payment page and come back to *Plans*; the plan starts
  when the payment has arrived, usually within seconds.
- **Manual payment**: you place an order, pay the way the seller describes on the order
  card, and can type a reference (a transaction number, your name). The plan starts when
  the seller has confirmed the payment.
- **A code**: type it under "Have a code?" and the plan starts at once.

### When a plan ends

Your rooms are paused — nobody can enter them, you included — and your files stay where
they are. Nothing is deleted. Buying a plan again reopens everything. If the new plan has
less storage than you use, delete files until it fits before adding new ones.

### Friends without an account

If your plan includes it, the **Invite** button in a room has a switch **Public link**.
Whoever opens that link types a name and is in the room as a guest, without an account.

- A guest takes a seat like anyone else.
- Guests start without the right to control playback or edit the queue; you can give it to
  a guest in the people list, like to any member. They can chat, and join the call if the
  room allows it.
- **Reset link** makes a new link and removes the guests who came in with the old one.
  Switching the public link off does the same. Use it when a link has travelled too far:
  a banned guest could otherwise come back under another name.
- Guests are forgotten after 24 hours or when they leave.

Friends with an account do not need the public link: the normal room link works for them.

### The demo room

When the seller has set one up, **Try the demo** opens a room with one film. Playback,
chat and reactions work as everywhere; the film cannot be changed, and one friend with an
account can join to see the sync. A demo room disappears after 24 hours.

### Your account

Under **Profile** you can change your e-mail address (the current password is asked) and
delete your account. Deleting removes your rooms, files and folders for good. There is no
"forgot password" e-mail: if you are locked out, write to the site's contact address and
the seller sets a new password for you.

### For the seller

Setting up plans, payments, codes, the demo and the site's texts is described step by
step in [examples/production](../examples/production/README.md). In short: **Admin → Plans**
defines what you sell, **Admin → Orders** is where you confirm manual payments, **Admin →
Codes** generates voucher codes, **Admin → Site** holds the name, texts, payment
instructions, demo and legal pages, and **Admin → Users → Set plan…** gives or removes a
plan by hand.
