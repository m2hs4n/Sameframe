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

pub async fn get(db: &SqlitePool, id: &str) -> sqlx::Result<Option<UploadRow>> {
    sqlx::query_as("SELECT * FROM uploads WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
}

pub async fn insert(
    db: &SqlitePool,
    id: &str,
    user_id: &str,
    folder_id: Option<&str>,
    name: &str,
    size: i64,
    now: i64,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO uploads (id, user_id, folder_id, name, size, received, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(id)
    .bind(user_id)
    .bind(folder_id)
    .bind(name)
    .bind(size)
    .bind(now)
    .bind(now)
    .execute(db)
    .await
    .map(|_| ())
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

pub async fn all_ids(db: &SqlitePool) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT id FROM uploads")
        .fetch_all(db)
        .await
}
