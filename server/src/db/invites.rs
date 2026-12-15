//! `invites` table.

use serde::Serialize;
use sqlx::{FromRow, SqliteExecutor, SqlitePool};

use super::users::Caps;

#[derive(Debug, Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub code: String,
    pub max_uses: i64,
    pub uses: i64,
    pub expires_at: i64,
    pub created_at: i64,
    pub can_create_rooms: bool,
    pub can_upload: bool,
    pub can_download: bool,
    pub can_manage_library: bool,
}

impl Invite {
    pub fn caps(&self) -> Caps {
        Caps {
            create_rooms: self.can_create_rooms,
            upload: self.can_upload,
            download: self.can_download,
            manage_library: self.can_manage_library,
        }
    }
}

/// Column list of [`Invite`], as a literal so queries stay `&'static str`.
macro_rules! columns {
    () => {
        "code, max_uses, uses, expires_at, created_at, can_create_rooms, \
         can_upload, can_download, can_manage_library"
    };
}

pub async fn list(db: &SqlitePool) -> sqlx::Result<Vec<Invite>> {
    sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM invites ORDER BY created_at DESC"
    ))
    .fetch_all(db)
    .await
}

pub async fn insert(
    db: &SqlitePool,
    code: &str,
    created_by: &str,
    caps: Caps,
    max_uses: i64,
    expires_at: i64,
    now: i64,
) -> sqlx::Result<Invite> {
    sqlx::query_as(concat!(
        "INSERT INTO invites (code, created_by, can_create_rooms, can_upload, can_download,
             can_manage_library, max_uses, uses, expires_at, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, 0, ?, ?)
         RETURNING ",
        columns!()
    ))
    .bind(code)
    .bind(created_by)
    .bind(caps.create_rooms)
    .bind(caps.upload)
    .bind(caps.download)
    .bind(caps.manage_library)
    .bind(max_uses)
    .bind(expires_at)
    .bind(now)
    .fetch_one(db)
    .await
}

/// A usable invite: exists, not expired, uses left.
pub async fn get_valid(
    db: impl SqliteExecutor<'_>,
    code: &str,
    now: i64,
) -> sqlx::Result<Option<Invite>> {
    sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM invites WHERE code = ? AND expires_at > ? AND uses < max_uses"
    ))
    .bind(code)
    .bind(now)
    .fetch_optional(db)
    .await
}

/// Consumes one use atomically; `false` if the invite was used up concurrently.
pub async fn consume(db: impl SqliteExecutor<'_>, code: &str, now: i64) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "UPDATE invites SET uses = uses + 1 WHERE code = ? AND expires_at > ? AND uses < max_uses",
    )
    .bind(code)
    .bind(now)
    .execute(db)
    .await?;
    Ok(r.rows_affected() == 1)
}

pub async fn delete(db: &SqlitePool, code: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("DELETE FROM invites WHERE code = ?")
        .bind(code)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}
