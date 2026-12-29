//! `uploads` table (resumable uploads in progress).

use sqlx::{FromRow, SqlitePool};

#[derive(Debug, Clone, FromRow)]
pub struct UploadRow {
    pub id: String,
    pub user_id: String,
    pub folder_id: Option<String>,
    pub name: String,
    pub size: i64,
    pub received: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// The upload `id` of `user_id`; anybody else's does not exist.
pub async fn get(db: &SqlitePool, id: &str, user_id: &str) -> sqlx::Result<Option<UploadRow>> {
    sqlx::query_as("SELECT * FROM uploads WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .fetch_optional(db)
        .await
}

/// Ids of a user's open uploads.
pub async fn ids_of_user(db: &SqlitePool, user_id: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT id FROM uploads WHERE user_id = ?")
        .bind(user_id)
        .fetch_all(db)
        .await
}

pub async fn count_for_user(db: &SqlitePool, user_id: &str) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM uploads WHERE user_id = ?")
        .bind(user_id)
        .fetch_one(db)
        .await
}

/// A new upload.
pub struct NewUpload<'a> {
    pub id: &'a str,
    pub user_id: &'a str,
    pub folder_id: Option<&'a str>,
    pub name: &'a str,
    pub size: i64,
}

/// Inserts an upload unless `user_id` already has `max_open` of them, or (with a `quota`)
/// their library files, open uploads, `extra_used` bytes and this one would exceed it
/// (PRODUCTION §5.1). Atomic: SQLite serialises writes. Returns whether it was inserted.
pub async fn insert(
    db: &SqlitePool,
    u: &NewUpload<'_>,
    now: i64,
    max_open: i64,
    quota: Option<i64>,
    extra_used: i64,
) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "INSERT INTO uploads (id, user_id, folder_id, name, size, received, created_at, updated_at)
         SELECT ?1, ?2, ?3, ?4, ?5, 0, ?6, ?6
         WHERE (SELECT COUNT(*) FROM uploads WHERE user_id = ?2) < ?7
           AND (?8 IS NULL OR
                (SELECT COALESCE(SUM(size), 0) FROM files WHERE owner_id = ?2)
                + (SELECT COALESCE(SUM(size), 0) FROM uploads WHERE user_id = ?2)
                + ?9 + ?5 <= ?8)",
    )
    .bind(u.id)
    .bind(u.user_id)
    .bind(u.folder_id)
    .bind(u.name)
    .bind(u.size)
    .bind(now)
    .bind(max_open)
    .bind(quota)
    .bind(extra_used)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn set_received(db: &SqlitePool, id: &str, received: i64, now: i64) -> sqlx::Result<()> {
    sqlx::query("UPDATE uploads SET received = ?, updated_at = ? WHERE id = ?")
        .bind(received)
        .bind(now)
        .bind(id)
        .execute(db)
        .await
        .map(|_| ())
}

pub async fn delete(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("DELETE FROM uploads WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// Deletes uploads idle since before `before`; returns their ids.
pub async fn delete_stale(db: &SqlitePool, before: i64) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("DELETE FROM uploads WHERE updated_at < ? RETURNING id")
        .bind(before)
        .fetch_all(db)
        .await
}

/// Bytes declared by all open uploads but not received yet.
pub async fn outstanding_bytes(db: &SqlitePool) -> sqlx::Result<u64> {
    let n: i64 =
        sqlx::query_scalar("SELECT COALESCE(SUM(MAX(size - received, 0)), 0) FROM uploads")
            .fetch_one(db)
            .await?;
    Ok(n.max(0) as u64)
}

pub async fn all_ids(db: &SqlitePool) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT id FROM uploads")
        .fetch_all(db)
        .await
}
