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

    /// Effective capabilities.
    pub fn caps(&self) -> Caps {
        let a = self.is_admin();
        Caps {
            create_rooms: a || self.can_create_rooms,
            upload: a || self.can_upload,
            download: a || self.can_download,
            manage_library: a || self.can_manage_library,
        }
    }

    pub fn to_api(&self) -> User {
        let caps = self.caps();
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
        }
    }

    pub fn to_ref(&self) -> UserRef {
        UserRef {
            id: self.id.clone(),
            name: self.display_name.clone(),
            avatar_color: self.avatar_color.clone(),
        }
    }

    pub fn brief(&self) -> UserBrief {
        UserBrief {
            id: self.id.clone(),
            name: self.display_name.clone(),
            avatar_color: self.avatar_color.clone(),
            is_admin: self.is_admin(),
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

pub async fn list(db: &SqlitePool) -> sqlx::Result<Vec<UserRow>> {
    sqlx::query_as("SELECT * FROM users ORDER BY username COLLATE NOCASE")
        .fetch_all(db)
        .await
}

pub async fn count(db: &SqlitePool) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(db)
        .await
}

/// Admins that are not disabled.
pub async fn count_active_admins(db: &SqlitePool) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'admin' AND disabled = 0")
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
             can_upload, can_download, can_manage_library, disabled, avatar_color, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?)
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
    .fetch_one(db)
    .await
}

/// Writes every mutable column of `u` back.
pub async fn update(db: &SqlitePool, u: &UserRow) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE users SET display_name = ?, password_hash = ?, role = ?, can_create_rooms = ?,
             can_upload = ?, can_download = ?, can_manage_library = ?, disabled = ?,
             avatar_color = ?
         WHERE id = ?",
    )
    .bind(&u.display_name)
    .bind(&u.password_hash)
    .bind(&u.role)
    .bind(u.can_create_rooms)
    .bind(u.can_upload)
    .bind(u.can_download)
    .bind(u.can_manage_library)
    .bind(u.disabled)
    .bind(&u.avatar_color)
    .bind(&u.id)
    .execute(db)
    .await
    .map(|_| ())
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

pub fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_unique_violation())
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
