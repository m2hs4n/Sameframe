//! `users` table.

use serde::Serialize;
use sqlx::{FromRow, SqliteExecutor, SqlitePool};

use crate::room::protocol::UserRef;
use crate::room::state::UserBrief;

#[derive(Debug, Clone, FromRow)]
pub struct UserRow {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub password_hash: String,
    pub role: String,
    pub can_create_rooms: bool,
    pub can_upload: bool,
    pub can_download: bool,
    pub can_manage_library: bool,
    pub disabled: bool,
    pub avatar_color: String,
    pub created_at: i64,
    pub last_seen_at: Option<i64>,
    pub email: Option<String>,
    /// Set for guests (PRODUCTION §3.3): the room they belong to.
    pub guest_room_id: Option<String>,
}

/// The `User` wire type.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_color: String,
    pub role: String,
    pub can_create_rooms: bool,
    pub can_upload: bool,
    pub can_download: bool,
    pub can_manage_library: bool,
    pub disabled: bool,
    pub created_at: i64,
    pub last_seen_at: Option<i64>,
    /// Only in the user's own and in admin responses (the only places a `User` is sent).
    pub email: Option<String>,
    pub guest: bool,
    /// The room a guest belongs to; only in the user's own `User` (`None` elsewhere).
    pub guest_room_id: Option<String>,
}

/// Capability flags (admins implicitly have all of them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    pub create_rooms: bool,
    pub upload: bool,
    pub download: bool,
    pub manage_library: bool,
}

impl UserRow {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }

    pub fn is_guest(&self) -> bool {
        self.guest_room_id.is_some()
    }

    /// Capabilities from the stored flags (admins have all). In production mode the flags of
    /// role `user` are derived instead: use `entitlements::Entitlement::caps`.
    pub fn caps(&self) -> Caps {
        let a = self.is_admin();
        Caps {
            create_rooms: a || self.can_create_rooms,
            upload: a || self.can_upload,
            download: a || self.can_download,
            manage_library: a || self.can_manage_library,
        }
    }

    /// The wire shape with the effective capabilities `caps` (see `entitlements`).
    pub fn to_api(&self, caps: Caps) -> User {
        User {
            id: self.id.clone(),
            username: self.username.clone(),
            display_name: self.display_name.clone(),
            avatar_color: self.avatar_color.clone(),
            role: self.role.clone(),
            can_create_rooms: caps.create_rooms,
            can_upload: caps.upload,
            can_download: caps.download,
            can_manage_library: caps.manage_library,
            disabled: self.disabled,
            created_at: self.created_at,
            last_seen_at: self.last_seen_at,
            email: self.email.clone(),
            guest: self.is_guest(),
            guest_room_id: None,
        }
    }

    /// The user's own wire shape: as `to_api`, plus `guestRoomId` (PRODUCTION §10.1).
    pub fn to_own_api(&self, caps: Caps) -> User {
        User {
            guest_room_id: self.guest_room_id.clone(),
            ..self.to_api(caps)
        }
    }

    pub fn to_ref(&self) -> UserRef {
        UserRef {
            id: self.id.clone(),
            name: self.display_name.clone(),
            avatar_color: self.avatar_color.clone(),
            guest: self.is_guest(),
        }
    }

    pub fn brief(&self) -> UserBrief {
        UserBrief {
            id: self.id.clone(),
            name: self.display_name.clone(),
            avatar_color: self.avatar_color.clone(),
            is_admin: self.is_admin(),
            guest: self.is_guest(),
        }
    }
}

/// Fields for a new account.
pub struct NewUser<'a> {
    pub username: &'a str,
    pub display_name: &'a str,
    pub password_hash: &'a str,
    pub role: &'a str,
    pub caps: Caps,
    pub avatar_color: &'a str,
    pub email: Option<&'a str>,
}

pub async fn get(db: impl SqliteExecutor<'_>, id: &str) -> sqlx::Result<Option<UserRow>> {
    sqlx::query_as("SELECT * FROM users WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
}

pub async fn by_username(db: &SqlitePool, username: &str) -> sqlx::Result<Option<UserRow>> {
    sqlx::query_as("SELECT * FROM users WHERE username = ?")
        .bind(username)
        .fetch_optional(db)
        .await
}

/// The account with this e-mail address (compared case-insensitively).
pub async fn by_email(db: &SqlitePool, email: &str) -> sqlx::Result<Option<UserRow>> {
    sqlx::query_as("SELECT * FROM users WHERE email = ? COLLATE NOCASE")
        .bind(email)
        .fetch_optional(db)
        .await
}

/// Accounts (guests are left out), by username.
pub async fn list(db: &SqlitePool) -> sqlx::Result<Vec<UserRow>> {
    sqlx::query_as(
        "SELECT * FROM users WHERE guest_room_id IS NULL ORDER BY username COLLATE NOCASE",
    )
    .fetch_all(db)
    .await
}

/// Accounts (guests not counted).
pub async fn count(db: &SqlitePool) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE guest_room_id IS NULL")
        .fetch_one(db)
        .await
}

/// Admins that are not disabled.
pub async fn count_active_admins(db: &SqlitePool) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'admin' AND disabled = 0")
        .fetch_one(db)
        .await
}

/// Guests that currently exist.
pub async fn count_guests(db: &SqlitePool) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE guest_room_id IS NOT NULL")
        .fetch_one(db)
        .await
}

pub async fn admin_exists(db: &SqlitePool) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE role = 'admin')")
        .fetch_one(db)
        .await
}

/// Inserts a user. A duplicate username surfaces as a unique-violation database error.
pub async fn insert(
    db: impl SqliteExecutor<'_>,
    id: &str,
    u: &NewUser<'_>,
    now: i64,
) -> sqlx::Result<UserRow> {
    sqlx::query_as(
        "INSERT INTO users (id, username, display_name, password_hash, role, can_create_rooms,
             can_upload, can_download, can_manage_library, disabled, avatar_color, created_at,
             email)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?)
         RETURNING *",
    )
    .bind(id)
    .bind(u.username)
    .bind(u.display_name)
    .bind(u.password_hash)
    .bind(u.role)
    .bind(u.caps.create_rooms)
    .bind(u.caps.upload)
    .bind(u.caps.download)
    .bind(u.caps.manage_library)
    .bind(u.avatar_color)
    .bind(now)
    .bind(u.email)
    .fetch_one(db)
    .await
}

// Updates touch only the columns they change, never a whole row from an earlier read: a
// request carrying a stale snapshot must not undo a concurrent change (e.g. re-enable an
// account an admin just disabled).

/// The user's own profile fields; `None` leaves a column unchanged. Returns the new row.
pub async fn update_profile(
    db: &SqlitePool,
    id: &str,
    display_name: Option<&str>,
    avatar_color: Option<&str>,
) -> sqlx::Result<Option<UserRow>> {
    sqlx::query_as(
        "UPDATE users SET display_name = COALESCE(?, display_name),
             avatar_color = COALESCE(?, avatar_color)
         WHERE id = ? RETURNING *",
    )
    .bind(display_name)
    .bind(avatar_color)
    .bind(id)
    .fetch_optional(db)
    .await
}

/// Sets a new password hash only if the current one is still `old`.
pub async fn replace_password(
    db: &SqlitePool,
    id: &str,
    old: &str,
    new: &str,
) -> sqlx::Result<bool> {
    let r = sqlx::query("UPDATE users SET password_hash = ? WHERE id = ? AND password_hash = ?")
        .bind(new)
        .bind(id)
        .bind(old)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// The fields an admin may change; each is written only when present.
#[derive(Debug, Default)]
pub struct AdminPatch<'a> {
    pub display_name: Option<&'a str>,
    pub role: Option<&'a str>,
    pub can_create_rooms: Option<bool>,
    pub can_upload: Option<bool>,
    pub can_download: Option<bool>,
    pub can_manage_library: Option<bool>,
    pub disabled: Option<bool>,
    pub password_hash: Option<&'a str>,
}

/// Applies an admin's changes. Returns the new row, `None` if the user is gone.
pub async fn update_admin(
    db: &SqlitePool,
    id: &str,
    p: &AdminPatch<'_>,
) -> sqlx::Result<Option<UserRow>> {
    sqlx::query_as(
        "UPDATE users SET display_name = COALESCE(?, display_name), role = COALESCE(?, role),
             can_create_rooms = COALESCE(?, can_create_rooms),
             can_upload = COALESCE(?, can_upload), can_download = COALESCE(?, can_download),
             can_manage_library = COALESCE(?, can_manage_library),
             disabled = COALESCE(?, disabled), password_hash = COALESCE(?, password_hash)
         WHERE id = ? RETURNING *",
    )
    .bind(p.display_name)
    .bind(p.role)
    .bind(p.can_create_rooms)
    .bind(p.can_upload)
    .bind(p.can_download)
    .bind(p.can_manage_library)
    .bind(p.disabled)
    .bind(p.password_hash)
    .bind(id)
    .fetch_optional(db)
    .await
}

/// Sets or clears the e-mail address; a taken one surfaces as a unique violation.
pub async fn set_email(db: &SqlitePool, id: &str, email: Option<&str>) -> sqlx::Result<bool> {
    let r = sqlx::query("UPDATE users SET email = ? WHERE id = ?")
        .bind(email)
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn touch_seen(db: &SqlitePool, id: &str, now: i64) -> sqlx::Result<()> {
    sqlx::query("UPDATE users SET last_seen_at = ? WHERE id = ?")
        .bind(now)
        .bind(id)
        .execute(db)
        .await
        .map(|_| ())
}

pub async fn delete(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// A password hash that no password verifies against (it is not a PHC string).
pub const NO_PASSWORD: &str = "!guest";

/// Inserts a guest of `room_id` (PRODUCTION §3.3): generated username, no usable password,
/// role `user`, no capabilities.
pub async fn insert_guest(
    db: impl SqliteExecutor<'_>,
    id: &str,
    room_id: &str,
    display_name: &str,
    avatar_color: &str,
    now: i64,
) -> sqlx::Result<UserRow> {
    let username = format!("guest-{}", crate::util::random_id(16));
    sqlx::query_as(
        "INSERT INTO users (id, username, display_name, password_hash, role, can_create_rooms,
             can_upload, can_download, can_manage_library, disabled, avatar_color, created_at,
             guest_room_id)
         VALUES (?, ?, ?, ?, 'user', 0, 0, 0, 0, 0, ?, ?, ?)
         RETURNING *",
    )
    .bind(id)
    .bind(username)
    .bind(display_name)
    .bind(NO_PASSWORD)
    .bind(avatar_color)
    .bind(now)
    .bind(room_id)
    .fetch_one(db)
    .await
}

/// Deletes a guest (their sessions and membership go with them). Accounts are untouched.
pub async fn delete_guest(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("DELETE FROM users WHERE id = ? AND guest_room_id IS NOT NULL")
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// Deletes every guest of a room and returns their ids.
pub async fn delete_guests_of_room(db: &SqlitePool, room_id: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("DELETE FROM users WHERE guest_room_id = ? RETURNING id")
        .bind(room_id)
        .fetch_all(db)
        .await
}

/// Guests without a live session, as `(id, room id)`.
pub async fn stale_guests(db: &SqlitePool, now: i64) -> sqlx::Result<Vec<(String, String)>> {
    sqlx::query_as(
        "SELECT u.id, u.guest_room_id FROM users u
         WHERE u.guest_room_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM sessions s
                           WHERE s.user_id = u.id AND s.expires_at > ?)",
    )
    .bind(now)
    .fetch_all(db)
    .await
}

pub fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_unique_violation())
}

/// A unique violation caused by the e-mail address (rather than the username).
pub fn is_email_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d)
        if d.is_unique_violation() && d.message().contains("email"))
}

/// A pleasant, deterministic-but-varied avatar colour for a new account.
pub fn pick_avatar_color() -> String {
    const PALETTE: [&str; 12] = [
        "#f97316", "#eab308", "#22c55e", "#14b8a6", "#06b6d4", "#3b82f6", "#6366f1", "#8b5cf6",
        "#d946ef", "#ec4899", "#f43f5e", "#84cc16",
    ];
    let mut b = [0u8; 1];
    crate::util::random_bytes(&mut b);
    PALETTE[b[0] as usize % PALETTE.len()].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn setup() -> (tempfile::TempDir, SqlitePool, UserRow) {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::connect(&dir.path().join("t.db")).await.unwrap();
        let new = NewUser {
            username: "sam",
            display_name: "Sam",
            password_hash: "old-hash",
            role: "user",
            caps: Caps {
                create_rooms: true,
                upload: true,
                download: false,
                manage_library: false,
            },
            avatar_color: "#123456",
            email: None,
        };
        let user = insert(&db, "u1", &new, 1).await.unwrap();
        (dir, db, user)
    }

    #[tokio::test]
    async fn stale_profile_update_keeps_admin_changes() {
        let (_dir, db, stale) = setup().await;
        // The user's request read the row (`stale`), then an admin disables the account,
        // demotes a flag and resets the password; then the user's update lands.
        let admin = AdminPatch {
            disabled: Some(true),
            can_upload: Some(false),
            password_hash: Some("reset-hash"),
            ..Default::default()
        };
        let after_admin = update_admin(&db, &stale.id, &admin).await.unwrap().unwrap();
        assert!(after_admin.disabled);
        assert_eq!(after_admin.display_name, "Sam");
        let u = update_profile(&db, &stale.id, Some("Sammy"), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(u.display_name, "Sammy");
        assert_eq!(u.avatar_color, "#123456");
        assert!(u.disabled, "a stale profile write re-enabled the account");
        assert!(!u.can_upload);
        assert!(u.can_create_rooms);
        assert_eq!(u.password_hash, "reset-hash");

        // A password change verified against the stale hash does not overwrite the reset.
        assert!(
            !replace_password(&db, &stale.id, &stale.password_hash, "mine")
                .await
                .unwrap()
        );
        assert!(
            replace_password(&db, &stale.id, "reset-hash", "mine")
                .await
                .unwrap()
        );
        let u = get(&db, &stale.id).await.unwrap().unwrap();
        assert_eq!((u.password_hash.as_str(), u.disabled), ("mine", true));

        // An admin patch only writes the fields it carries.
        let u = update_admin(
            &db,
            &stale.id,
            &AdminPatch {
                role: Some("admin"),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(
            (u.role.as_str(), u.display_name.as_str()),
            ("admin", "Sammy")
        );
        assert!(u.disabled);
        assert!(
            update_profile(&db, "nobody", Some("x"), None)
                .await
                .unwrap()
                .is_none()
        );
    }
}
