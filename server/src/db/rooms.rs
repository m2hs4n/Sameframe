//! `rooms`, `room_members` and `queue_items`.

use sqlx::{FromRow, SqlitePool};

use crate::room::protocol::{Media, PermOverrides, Playback, RoomSettings, UserRef};
use crate::room::state::{MemberRecord, StoredRole, UserBrief};

/// A room joined with its owner's display data.
#[derive(Debug, Clone, FromRow)]
pub struct RoomRow {
    pub id: String,
    pub name: String,
    pub owner_id: String,
    pub listed: bool,
    pub locked: bool,
    pub default_control: bool,
    pub default_queue: bool,
    pub default_chat: bool,
    pub default_call: bool,
    pub autoplay_next: bool,
    pub guest_access: bool,
    /// The public link's token (kept while the link is off, replaced by a reset).
    pub guest_token: Option<String>,
    /// A demo room (PRODUCTION §6).
    pub demo: bool,
    pub playback: Option<String>,
    pub created_at: i64,
    pub last_active_at: i64,
    pub owner_name: String,
    pub owner_color: String,
}

impl RoomRow {
    pub fn settings(&self) -> RoomSettings {
        RoomSettings {
            listed: self.listed,
            locked: self.locked,
            default_control: self.default_control,
            default_queue: self.default_queue,
            default_chat: self.default_chat,
            default_call: self.default_call,
            autoplay_next: self.autoplay_next,
            guest_access: self.guest_access,
        }
    }

    pub fn owner_ref(&self) -> UserRef {
        UserRef {
            id: self.owner_id.clone(),
            name: self.owner_name.clone(),
            avatar_color: self.owner_color.clone(),
            guest: false,
        }
    }

    /// The stored playback snapshot, if any and if readable.
    pub fn playback_snapshot(&self) -> Option<Playback> {
        let raw = self.playback.as_deref()?;
        match serde_json::from_str(raw) {
            Ok(p) => Some(p),
            Err(e) => {
                tracing::warn!(room = %self.id, error = %e, "ignoring unreadable playback snapshot");
                None
            }
        }
    }
}

/// `SELECT` prefix shared by every room query (as a literal for `concat!`).
macro_rules! room_select {
    () => {
        "SELECT r.id, r.name, r.owner_id, r.listed, r.locked, r.default_control,
                r.default_queue, r.default_chat, r.default_call, r.autoplay_next,
                r.guest_access, r.guest_token, r.demo, r.playback,
                r.created_at,
                r.last_active_at, u.display_name AS owner_name, u.avatar_color AS owner_color
         FROM rooms r JOIN users u ON u.id = r.owner_id "
    };
}

pub async fn get(db: &SqlitePool, id: &str) -> sqlx::Result<Option<RoomRow>> {
    sqlx::query_as(concat!(room_select!(), "WHERE r.id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await
}

pub async fn list_owned(db: &SqlitePool, user_id: &str) -> sqlx::Result<Vec<RoomRow>> {
    sqlx::query_as(concat!(
        room_select!(),
        "WHERE r.owner_id = ? ORDER BY r.last_active_at DESC"
    ))
    .bind(user_id)
    .fetch_all(db)
    .await
}

/// Listed rooms not owned by the user and not banning them.
pub async fn list_listed(db: &SqlitePool, user_id: &str) -> sqlx::Result<Vec<RoomRow>> {
    sqlx::query_as(concat!(
        room_select!(),
        "WHERE r.listed = 1 AND r.owner_id != ?1
           AND NOT EXISTS (SELECT 1 FROM room_members m
                           WHERE m.room_id = r.id AND m.user_id = ?1 AND m.banned = 1)
         ORDER BY r.last_active_at DESC"
    ))
    .bind(user_id)
    .fetch_all(db)
    .await
}

/// Rooms the user joined before (not owned, not banned), by last visit; listed rooms only
/// with `include_listed` (production mode, where nothing is listed).
pub async fn list_recent(
    db: &SqlitePool,
    user_id: &str,
    include_listed: bool,
) -> sqlx::Result<Vec<RoomRow>> {
    sqlx::query_as(concat!(
        room_select!(),
        "JOIN room_members m ON m.room_id = r.id AND m.user_id = ?1
         WHERE r.owner_id != ?1 AND (?2 OR r.listed = 0) AND m.banned = 0
         ORDER BY m.last_seen_at DESC LIMIT 20"
    ))
    .bind(user_id)
    .bind(include_listed)
    .fetch_all(db)
    .await
}

pub async fn count(db: &SqlitePool) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM rooms")
        .fetch_one(db)
        .await
}

pub async fn owned_ids(db: &SqlitePool, user_id: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT id FROM rooms WHERE owner_id = ?")
        .bind(user_id)
        .fetch_all(db)
        .await
}

/// What [`insert`] needs besides name, owner and settings.
#[derive(Debug, Clone, Copy, Default)]
pub struct NewRoomOpts<'a> {
    /// Refuse when the owner already owns this many rooms (demo rooms not counted); checked
    /// in the same statement as the insert, so concurrent creations cannot both pass.
    pub max_rooms: Option<i64>,
    /// A demo room (PRODUCTION §6): refused when the owner already has one.
    pub demo: bool,
    /// Initial playback snapshot (JSON).
    pub playback: Option<&'a str>,
}

/// Creates a room and the owner's membership row. `false` (nothing written) when a limit
/// of `opts` refused it.
pub async fn insert(
    db: &SqlitePool,
    id: &str,
    name: &str,
    owner_id: &str,
    s: &RoomSettings,
    now: i64,
    opts: NewRoomOpts<'_>,
) -> sqlx::Result<bool> {
    let mut tx = db.begin().await?;
    let r = sqlx::query(
        "INSERT INTO rooms (id, name, owner_id, listed, locked, default_control, default_queue,
             default_chat, default_call, autoplay_next, guest_access, playback, created_at,
             last_active_at, demo)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13, ?14
         WHERE (?15 IS NULL OR ?14
                OR (SELECT COUNT(*) FROM rooms WHERE owner_id = ?3 AND demo = 0) < ?15)
           AND NOT (?14 AND EXISTS (SELECT 1 FROM rooms WHERE owner_id = ?3 AND demo = 1))",
    )
    .bind(id)
    .bind(name)
    .bind(owner_id)
    .bind(s.listed)
    .bind(s.locked)
    .bind(s.default_control)
    .bind(s.default_queue)
    .bind(s.default_chat)
    .bind(s.default_call)
    .bind(s.autoplay_next)
    .bind(s.guest_access)
    .bind(opts.playback)
    .bind(now)
    .bind(opts.demo)
    .bind(opts.max_rooms)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO room_members (room_id, user_id, role, banned, joined_at, last_seen_at)
         VALUES (?, ?, 'member', 0, ?, ?)",
    )
    .bind(id)
    .bind(owner_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Gives the room a public-link token unless it has one; returns the token.
pub async fn ensure_guest_token(db: &SqlitePool, id: &str, fresh: &str) -> sqlx::Result<String> {
    sqlx::query_scalar(
        "UPDATE rooms SET guest_token = COALESCE(guest_token, ?) WHERE id = ? RETURNING guest_token",
    )
    .bind(fresh)
    .bind(id)
    .fetch_one(db)
    .await
}

/// Replaces the room's public-link token (the old link stops working).
pub async fn set_guest_token(db: &SqlitePool, id: &str, token: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE rooms SET guest_token = ? WHERE id = ?")
        .bind(token)
        .bind(id)
        .execute(db)
        .await
        .map(|_| ())
}

/// The room whose public link carries `token` (whether or not the link is on).
pub async fn by_guest_token(db: &SqlitePool, token: &str) -> sqlx::Result<Option<RoomRow>> {
    sqlx::query_as(concat!(room_select!(), "WHERE r.guest_token = ?"))
        .bind(token)
        .fetch_optional(db)
        .await
}

/// The user's demo room, if any.
pub async fn demo_of(db: &SqlitePool, user_id: &str) -> sqlx::Result<Option<RoomRow>> {
    sqlx::query_as(concat!(
        room_select!(),
        "WHERE r.owner_id = ? AND r.demo = 1"
    ))
    .bind(user_id)
    .fetch_optional(db)
    .await
}

/// Deletes demo rooms created at or before `before` (all of them with `i64::MAX`) and
/// returns their ids.
pub async fn delete_demos(db: &SqlitePool, before: i64) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("DELETE FROM rooms WHERE demo = 1 AND created_at <= ? RETURNING id")
        .bind(before)
        .fetch_all(db)
        .await
}

/// Updates name, owner and settings.
pub async fn update(
    db: &SqlitePool,
    id: &str,
    name: &str,
    owner_id: &str,
    s: &RoomSettings,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE rooms SET name = ?, owner_id = ?, listed = ?, locked = ?, default_control = ?,
             default_queue = ?, default_chat = ?, default_call = ?, autoplay_next = ?,
             guest_access = ?
         WHERE id = ?",
    )
    .bind(name)
    .bind(owner_id)
    .bind(s.listed)
    .bind(s.locked)
    .bind(s.default_control)
    .bind(s.default_queue)
    .bind(s.default_chat)
    .bind(s.default_call)
    .bind(s.autoplay_next)
    .bind(s.guest_access)
    .bind(id)
    .execute(db)
    .await
    .map(|_| ())
}

pub async fn delete(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("DELETE FROM rooms WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn save_playback(db: &SqlitePool, id: &str, json: &str, now: i64) -> sqlx::Result<()> {
    sqlx::query("UPDATE rooms SET playback = ?, last_active_at = ? WHERE id = ?")
        .bind(json)
        .bind(now)
        .bind(id)
        .execute(db)
        .await
        .map(|_| ())
}

/// `Some(banned)` if the user has a membership row.
pub async fn membership(
    db: &SqlitePool,
    room_id: &str,
    user_id: &str,
) -> sqlx::Result<Option<bool>> {
    sqlx::query_scalar("SELECT banned FROM room_members WHERE room_id = ? AND user_id = ?")
        .bind(room_id)
        .bind(user_id)
        .fetch_optional(db)
        .await
}

#[derive(FromRow)]
struct RosterRow {
    user_id: String,
    role: String,
    can_control: Option<bool>,
    can_queue: Option<bool>,
    can_chat: Option<bool>,
    can_call: Option<bool>,
    banned: bool,
    display_name: String,
    avatar_color: String,
    user_role: String,
    guest: bool,
}

/// Every known member of a room with their current profile.
pub async fn roster(db: &SqlitePool, room_id: &str) -> sqlx::Result<Vec<MemberRecord>> {
    let rows: Vec<RosterRow> = sqlx::query_as(
        "SELECT m.user_id, m.role, m.can_control, m.can_queue, m.can_chat, m.can_call, m.banned,
                u.display_name, u.avatar_color, u.role AS user_role,
                u.guest_room_id IS NOT NULL AS guest
         FROM room_members m JOIN users u ON u.id = m.user_id
         WHERE m.room_id = ?",
    )
    .bind(room_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| MemberRecord {
            user: UserBrief {
                id: r.user_id,
                name: r.display_name,
                avatar_color: r.avatar_color,
                is_admin: r.user_role == "admin",
                guest: r.guest,
            },
            role: if r.role == "moderator" {
                StoredRole::Moderator
            } else {
                StoredRole::Member
            },
            overrides: PermOverrides {
                control: r.can_control,
                queue: r.can_queue,
                chat: r.can_chat,
                call: r.can_call,
            },
            banned: r.banned,
        })
        .collect())
}

pub async fn upsert_member(
    db: &SqlitePool,
    room_id: &str,
    user_id: &str,
    role: StoredRole,
    o: &PermOverrides,
    banned: bool,
    now: i64,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO room_members (room_id, user_id, role, can_control, can_queue, can_chat,
             can_call, banned, joined_at, last_seen_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
         ON CONFLICT (room_id, user_id) DO UPDATE SET
             role = excluded.role, can_control = excluded.can_control,
             can_queue = excluded.can_queue, can_chat = excluded.can_chat,
             can_call = excluded.can_call, banned = excluded.banned,
             last_seen_at = excluded.last_seen_at",
    )
    .bind(room_id)
    .bind(user_id)
    .bind(role.as_str())
    .bind(o.control)
    .bind(o.queue)
    .bind(o.chat)
    .bind(o.call)
    .bind(banned)
    .bind(now)
    .execute(db)
    .await
    .map(|_| ())
}

/// The stored queue, in order. Unreadable entries are skipped.
pub async fn queue(db: &SqlitePool, room_id: &str) -> sqlx::Result<Vec<Media>> {
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT media FROM queue_items WHERE room_id = ? ORDER BY sort")
            .bind(room_id)
            .fetch_all(db)
            .await?;
    Ok(rows
        .iter()
        .filter_map(|raw| serde_json::from_str(raw).ok())
        .collect())
}

/// Replaces the stored queue with `items` in one transaction.
pub async fn save_queue(db: &SqlitePool, room_id: &str, items: &[Media]) -> sqlx::Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM queue_items WHERE room_id = ?")
        .bind(room_id)
        .execute(&mut *tx)
        .await?;
    for (i, m) in items.iter().enumerate() {
        let json = serde_json::to_string(m).expect("media serializes");
        sqlx::query(
            "INSERT INTO queue_items (id, room_id, sort, media, added_by, added_at)
             VALUES (?, ?, ?, ?, (SELECT id FROM users WHERE id = ?), ?)",
        )
        .bind(&m.id)
        .bind(room_id)
        .bind(i as f64)
        .bind(json)
        .bind(&m.added_by.id)
        .bind(m.added_at)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}
