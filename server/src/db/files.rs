//! `files` table (library files).

use serde::Serialize;
use sqlx::{FromRow, SqlitePool};

use super::folders::{DoomedFile, user_ref};
use super::{Scope, bind_scope, scope_sql};
use crate::room::protocol::{Subtitle, UserRef};

/// A file joined with its owner's display data.
#[derive(Debug, Clone, FromRow)]
pub struct FileRow {
    pub id: String,
    pub folder_id: Option<String>,
    pub name: String,
    pub storage_path: String,
    pub size: i64,
    pub mime: String,
    pub kind: String,
    pub duration: Option<f64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub container: Option<String>,
    pub compat: String,
    pub status: String,
    pub error: Option<String>,
    pub thumb_at: Option<i64>,
    pub owner_id: Option<String>,
    pub source: String,
    pub source_url: Option<String>,
    pub created_at: i64,
    pub owner_name: Option<String>,
    pub owner_color: Option<String>,
}

/// The `LibraryFile` wire type.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFile {
    pub id: String,
    pub folder_id: Option<String>,
    pub name: String,
    pub size: i64,
    pub mime: String,
    pub kind: String,
    pub duration: Option<f64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub container: Option<String>,
    pub compat: String,
    pub status: String,
    pub error: Option<String>,
    pub thumbnail: Option<String>,
    pub owner: Option<UserRef>,
    pub source: String,
    pub source_url: Option<String>,
    pub subtitles: Vec<Subtitle>,
    pub created_at: i64,
}

pub const PROCESSING: &str = "processing";
pub const READY: &str = "ready";
pub const FAILED: &str = "failed";

impl FileRow {
    pub fn thumbnail_url(&self) -> Option<String> {
        self.thumb_at
            .map(|v| format!("/api/files/{}/thumb?v={v}", self.id))
    }

    /// The wire form with the given tracks. Use [`FileRow::api`] / [`api_many`], which
    /// load them.
    fn to_api_with(&self, subtitles: Vec<Subtitle>) -> LibraryFile {
        LibraryFile {
            id: self.id.clone(),
            folder_id: self.folder_id.clone(),
            name: self.name.clone(),
            size: self.size,
            mime: self.mime.clone(),
            kind: self.kind.clone(),
            duration: self.duration,
            width: self.width,
            height: self.height,
            video_codec: self.video_codec.clone(),
            audio_codec: self.audio_codec.clone(),
            container: self.container.clone(),
            compat: self.compat.clone(),
            status: self.status.clone(),
            error: self.error.clone(),
            thumbnail: self.thumbnail_url(),
            owner: user_ref(&self.owner_id, &self.owner_name, &self.owner_color),
            source: self.source.clone(),
            source_url: self.source_url.clone(),
            subtitles,
            created_at: self.created_at,
        }
    }

    /// The `LibraryFile` wire form, with its subtitle tracks.
    pub async fn api(&self, db: &SqlitePool) -> sqlx::Result<LibraryFile> {
        let subtitles = super::subtitles::for_file(db, &self.id).await?;
        Ok(self.to_api_with(subtitles))
    }
}

/// Wire forms of many files; their tracks are loaded in one query (per 500 files).
pub async fn api_many(db: &SqlitePool, rows: &[FileRow]) -> sqlx::Result<Vec<LibraryFile>> {
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    let mut subs = super::subtitles::for_files(db, &ids).await?;
    Ok(rows
        .iter()
        .map(|r| r.to_api_with(subs.remove(&r.id).unwrap_or_default()))
        .collect())
}

const SELECT: &str = "SELECT f.*, u.display_name AS owner_name, u.avatar_color AS owner_color
    FROM files f LEFT JOIN users u ON u.id = f.owner_id";

/// Any file, whoever owns it. For internal use; requests go through [`get_in`].
pub async fn get(db: &SqlitePool, id: &str) -> sqlx::Result<Option<FileRow>> {
    sqlx::query_as(&format!("{SELECT} WHERE f.id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await
}

/// A file in `scope`; anybody else's does not exist.
pub async fn get_in(db: &SqlitePool, id: &str, scope: Scope<'_>) -> sqlx::Result<Option<FileRow>> {
    let sql = format!("{SELECT} WHERE f.id = ? AND {}", scope_sql("f"));
    let q = sqlx::query_as(&sql).bind(id);
    bind_scope!(q, scope).fetch_optional(db).await
}

/// Files in `scope` directly in `folder` (None = root), by name.
pub async fn in_folder(
    db: &SqlitePool,
    folder: Option<&str>,
    scope: Scope<'_>,
) -> sqlx::Result<Vec<FileRow>> {
    let sql = format!(
        "{SELECT} WHERE f.folder_id IS ? AND {} ORDER BY f.name COLLATE NOCASE",
        scope_sql("f")
    );
    let q = sqlx::query_as(&sql).bind(folder);
    bind_scope!(q, scope).fetch_all(db).await
}

/// The owner of a file: `None` if there is no such file, `Some(None)` for a shared one.
pub async fn owner_of(db: &SqlitePool, id: &str) -> sqlx::Result<Option<Option<String>>> {
    sqlx::query_scalar("SELECT owner_id FROM files WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
}

/// Every file a user owns, wherever it is.
pub async fn owned_by(db: &SqlitePool, user_id: &str) -> sqlx::Result<Vec<DoomedFile>> {
    sqlx::query_as("SELECT id, folder_id, storage_path, owner_id FROM files WHERE owner_id = ?")
        .bind(user_id)
        .fetch_all(db)
        .await
}

/// Deletes every file a user owns (their subtitle rows go with them).
pub async fn delete_owned_by(db: &SqlitePool, user_id: &str) -> sqlx::Result<u64> {
    let r = sqlx::query("DELETE FROM files WHERE owner_id = ?")
        .bind(user_id)
        .execute(db)
        .await?;
    Ok(r.rows_affected())
}

/// Case-insensitive substring search on names in `scope`, optionally by kind. At most
/// `limit` rows.
pub async fn search(
    db: &SqlitePool,
    query: &str,
    kind: Option<&str>,
    limit: i64,
    scope: Scope<'_>,
) -> sqlx::Result<Vec<FileRow>> {
    let escaped: String = query
        .chars()
        .flat_map(|c| match c {
            '%' | '_' | '\\' => vec!['\\', c],
            c => vec![c],
        })
        .collect();
    let sql = format!(
        "{SELECT} WHERE f.name LIKE ? ESCAPE '\\' AND (? IS NULL OR f.kind = ?) AND {}
         ORDER BY f.name COLLATE NOCASE LIMIT ?",
        scope_sql("f")
    );
    let q = sqlx::query_as(&sql)
        .bind(format!("%{escaped}%"))
        .bind(kind)
        .bind(kind);
    bind_scope!(q, scope).bind(limit).fetch_all(db).await
}

/// Fields of a newly ingested file (status `processing`).
pub struct NewFile<'a> {
    pub id: &'a str,
    pub folder_id: Option<&'a str>,
    pub name: &'a str,
    pub storage_path: &'a str,
    pub size: i64,
    pub mime: &'a str,
    pub kind: &'a str,
    pub owner_id: Option<&'a str>,
    pub source: &'a str,
    pub source_url: Option<&'a str>,
}

pub async fn insert(db: &SqlitePool, f: &NewFile<'_>, now: i64) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO files (id, folder_id, name, storage_path, size, mime, kind, status,
             owner_id, source, source_url, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, 'processing', ?, ?, ?, ?)",
    )
    .bind(f.id)
    .bind(f.folder_id)
    .bind(f.name)
    .bind(f.storage_path)
    .bind(f.size)
    .bind(f.mime)
    .bind(f.kind)
    .bind(f.owner_id)
    .bind(f.source)
    .bind(f.source_url)
    .bind(now)
    .execute(db)
    .await
    .map(|_| ())
}

/// Rename and/or move.
pub async fn update_place(
    db: &SqlitePool,
    id: &str,
    name: &str,
    folder_id: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query("UPDATE files SET name = ?, folder_id = ? WHERE id = ?")
        .bind(name)
        .bind(folder_id)
        .bind(id)
        .execute(db)
        .await
        .map(|_| ())
}

/// Marks a `ready` file as `processing` again (conversion). False if it was not `ready`.
pub async fn begin_convert(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "UPDATE files SET status = 'processing', error = NULL WHERE id = ? AND status = 'ready'",
    )
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// The outcome of processing: everything the pipeline learned about the file.
#[derive(Debug, Clone)]
pub struct Processed {
    pub name: String,
    pub storage_path: String,
    pub size: i64,
    pub mime: String,
    pub kind: String,
    pub duration: Option<f64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub container: Option<String>,
    pub compat: String,
    pub thumb_at: Option<i64>,
    /// Shown on a `ready` file, e.g. after a failed conversion.
    pub error: Option<String>,
}

/// Stores the outcome of processing. False if the file is gone or no longer `processing`.
pub async fn set_ready(db: &SqlitePool, id: &str, p: &Processed) -> sqlx::Result<bool> {
    sqlx::query(
        "UPDATE files SET name = ?, storage_path = ?, size = ?, mime = ?, kind = ?, duration = ?,
             width = ?, height = ?, video_codec = ?, audio_codec = ?, container = ?, compat = ?,
             thumb_at = ?, error = ?, status = 'ready'
         WHERE id = ? AND status = 'processing'",
    )
    .bind(&p.name)
    .bind(&p.storage_path)
    .bind(p.size)
    .bind(&p.mime)
    .bind(&p.kind)
    .bind(p.duration)
    .bind(p.width)
    .bind(p.height)
    .bind(&p.video_codec)
    .bind(&p.audio_codec)
    .bind(&p.container)
    .bind(&p.compat)
    .bind(p.thumb_at)
    .bind(&p.error)
    .bind(id)
    .execute(db)
    .await
    .map(|r| r.rows_affected() > 0)
}

pub async fn set_failed(db: &SqlitePool, id: &str, error: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE files SET status = 'failed', error = ?, thumb_at = NULL WHERE id = ?")
        .bind(error)
        .bind(id)
        .execute(db)
        .await
        .map(|_| ())
}

pub async fn delete(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("DELETE FROM files WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// Files left in `processing` (e.g. by a restart).
pub async fn processing_ids(db: &SqlitePool) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT id FROM files WHERE status = 'processing' ORDER BY created_at")
        .fetch_all(db)
        .await
}

/// `(count, total bytes)` of the library.
pub async fn totals(db: &SqlitePool) -> sqlx::Result<(i64, i64)> {
    sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(size), 0) FROM files")
        .fetch_one(db)
        .await
}
