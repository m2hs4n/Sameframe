//! `sessions` table. Only the SHA-256 of a token is ever stored.

use sqlx::{SqliteExecutor, SqlitePool};

use super::users::UserRow;

pub async fn insert(
    db: impl SqliteExecutor<'_>,
    token_hash: &[u8; 32],
    user_id: &str,
    now: i64,
    expires_at: i64,
    user_agent: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at, last_used_at, user_agent)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&token_hash[..])
    .bind(user_id)
    .bind(now)
    .bind(expires_at)
    .bind(now)
    .bind(user_agent)
    .execute(db)
    .await
    .map(|_| ())
}

#[derive(Debug, sqlx::FromRow)]
pub struct SessionUser {
    pub last_used_at: i64,
    #[sqlx(flatten)]
    pub user: UserRow,
}

/// The user owning a live (unexpired) session.
pub async fn lookup(
    db: &SqlitePool,
    token_hash: &[u8; 32],
    now: i64,
) -> sqlx::Result<Option<SessionUser>> {
    sqlx::query_as(
        "SELECT s.last_used_at, u.*
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ? AND s.expires_at > ?",
    )
    .bind(&token_hash[..])
    .bind(now)
    .fetch_optional(db)
    .await
}

/// Sliding expiry: pushes `expires_at` out (`None` keeps it) and records use (also the
/// user's last seen).
pub async fn touch(
    db: &SqlitePool,
    token_hash: &[u8; 32],
    user_id: &str,
    now: i64,
    expires_at: Option<i64>,
) -> sqlx::Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query(
        "UPDATE sessions SET last_used_at = ?, expires_at = COALESCE(?, expires_at)
         WHERE token_hash = ?",
    )
    .bind(now)
    .bind(expires_at)
    .bind(&token_hash[..])
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE users SET last_seen_at = ? WHERE id = ?")
        .bind(now)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

pub async fn delete(db: &SqlitePool, token_hash: &[u8; 32]) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
        .bind(&token_hash[..])
        .execute(db)
        .await
        .map(|_| ())
}

/// Revokes every session of a user except `keep` (if given).
pub async fn delete_for_user(
    db: &SqlitePool,
    user_id: &str,
    keep: Option<&[u8; 32]>,
) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM sessions WHERE user_id = ? AND token_hash IS NOT ?")
        .bind(user_id)
        .bind(keep.map(|k| &k[..]))
        .execute(db)
        .await
        .map(|_| ())
}

pub async fn delete_expired(db: &SqlitePool, now: i64) -> sqlx::Result<u64> {
    let r = sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(now)
        .execute(db)
        .await?;
    Ok(r.rows_affected())
}
