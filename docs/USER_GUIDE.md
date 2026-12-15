# User guide

- [For the administrator](#for-the-administrator): first sign-in, accounts, invites,
  permissions, system
- [Rooms](#rooms): creating, inviting, what can be played, the queue
- [Moderating a room](#moderating-a-room): roles, permissions, kick and ban, settings
- [The player](#the-player): sync, controls, keyboard shortcuts, phones
- [Library](#library): folders, uploads, conversion
- [Downloads](#downloads): saving videos from links on the server, scheduling

## For the administrator

### First sign-in

On its first start Matinee creates an admin account. Unless `MATINEE_ADMIN_PASSWORD` was
set, the password is random and printed **once** in the server log:

```sh
docker compose logs matinee | grep -A3 "first admin"
```

Sign in with `admin` and that password, then change it under **Profile → Change
password**. Changing your password signs out your other sessions.

### Accounts

Matinee is a closed system: there is no public sign-up. Two global roles exist:

- **admin** — everything, in every room, plus the Admin page.
- **user** — what their permission flags allow.

Create people in **Admin → Users → New user** (username, display name, password — use
*Generate* and send it to them — role and permissions), or send them an invite link.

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
the versions of Matinee, ffmpeg and yt-dlp — the first place to look when downloads or
conversions misbehave.

## Rooms

### Creating and sharing

**Rooms → New room**: a name, whether it is shown on everyone's dashboard ("listed"),
and what members may do by default: control playback, edit the queue, chat. You can change
all of this later.

Share the room by copying its link (the **Invite** button in the room copies it). Anyone
with an account and the link can join, unless they are banned or the room is locked. The
dashboard shows *Your rooms*, rooms you recently visited and listed rooms, with how many
people are watching right now.

### What can be played

Paste a link into the bar under the player (on a phone: the `+` button):

| You paste | It plays as |
|---|---|
| a YouTube link (watch, `youtu.be`, shorts, live, music, embed) | the YouTube player; every viewer chooses their own quality in it |
| a link to a video or audio file (`.mp4 .webm .mov .m4v .ogv .mkv`, `.mp3 .m4a .aac .ogg .opus .flac .wav …`) | Matinee's own player, loaded by each viewer straight from that host |
| an HLS stream (`.m3u8`) | Matinee's own player (hls.js, or native on Safari) |
| any other web page | tried as a direct link, with a warning that it probably will not play, and a **Download to library** button if you have the Download permission |

Or press **Library** and pick a file from the shared library.

Every viewer loads the media **directly** — from YouTube, from the remote host or from
the Matinee server — at their own best quality. The server only synchronises play,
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
| Control playback, edit queue, chat | always | always | room default or per-person setting |
| Change member permissions, kick, ban, unban | yes | members only | — |
| Make / remove moderators, transfer ownership | yes | — | — |
| Rename, settings, lock, delete room | yes | — | — |

A global admin can do everything the owner can, in every room.

### Per-person permissions

In the **People** tab, each person shows three small icons — player control, queue,
chat. Click one (or use the `⋯` menu) to allow or forbid that person regardless of the
room defaults; choose the default again to make them follow the room setting. Examples:

- A movie night where only you control the player: turn off **Members can control
  playback** in Settings; give one friend control from their `⋯` menu.
- Someone spamming the chat: **Mute chat** on that person.

People without control still watch in sync; their play/pause/seek controls are shown
dimmed with a lock and an explanation. On YouTube, if they press pause in the YouTube
player anyway, their player snaps back to the room.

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
your connection hiccups, Matinee nudges your playback speed slightly or jumps to the right
spot; you do not need to do anything. The pill at the top shows the state: **In sync**
(with the latency to the server), **Syncing…**, or **Reconnecting…** (your video keeps
playing meanwhile; the room state is restored when the connection is back).

Local things are yours alone: volume and mute, fullscreen, picture-in-picture, and on
YouTube the quality and captions.

### Controls

Play/pause, seek bar (shows buffered ranges; the jump happens when you release), time,
volume, speed (0.5×–2×, shared with the room), picture-in-picture and fullscreen. Click
the video to play/pause, double-click for fullscreen. On touch screens tap to show the
controls, double-tap the left or right side to jump 10 s.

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
| `t` | theatre mode (hide the sidebar) |

### Autoplay and phones

Browsers block sound before you have interacted with a page. When that happens Matinee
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

1. Paste the link. Matinee checks it first and shows the title and thumbnail. Links
   without a video (audio-only pages, images, playlists) are refused — downloads are
   **video only**.
2. Choose the target folder and a quality cap: Best, 2160p, 1440p, 1080p (default),
   720p or 480p. Matinee prefers H.264 + AAC in MP4, which plays everywhere.
3. Choose **when**:
   - **Now** — starts as soon as a slot is free (by default two downloads run at once).
   - **Later…** — at a date and time you pick, e.g. at night.
   - **Hold** — waits until you press **Start now**.

The list shows progress, speed and remaining time live. Active jobs can be cancelled
(partial files are removed); failed or cancelled jobs can be retried. Scheduled jobs
survive server restarts. When a job completes, the file goes through the usual
processing and appears in the chosen folder.

You see your own downloads; admins see everyone's.

If downloads fail with messages like "Sign in to confirm you're not a bot", the server
needs an updated yt-dlp or YouTube cookies — see
[CONFIGURATION.md](CONFIGURATION.md#yt-dlp-configuration-cookies-proxy).
