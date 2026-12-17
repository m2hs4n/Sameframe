//! `subtitles` table: WebVTT tracks of library files (ARCHITECTURE §16).

use std::collections::HashMap;

use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool};

use crate::room::protocol::Subtitle;

/// At most this many tracks per file, whatever their origin.
pub const MAX_PER_FILE: i64 = 32;

pub const EMBEDDED: &str = "embedded";
pub const UPLOAD: &str = "upload";
pub const DOWNLOAD: &str = "download";

#[derive(Debug, Clone, FromRow)]
pub struct SubtitleRow {
    pub id: String,
    pub file_id: String,
    pub label: String,
    pub language: Option<String>,
    pub origin: String,
    pub vtt_path: String,
    pub version: String,
    pub source_path: Option<String>,
    pub encoding: Option<String>,
    pub created_by: Option<String>,
    pub created_at: i64,
}

impl SubtitleRow {
    pub fn to_api(&self) -> Subtitle {
        Subtitle {
            id: self.id.clone(),
            file_id: self.file_id.clone(),
            label: self.label.clone(),
            language: self.language.clone(),
            origin: self.origin.clone(),
            url: format!("/api/subtitles/{}.vtt?v={}", self.id, self.version),
            created_at: self.created_at,
        }
    }

    /// Blobs on disk (relative to the data dir).
    pub fn blobs(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.vtt_path.as_str()).chain(self.source_path.as_deref())
    }
}

/// PROTOCOL order: by language (unknown last), then label.
const ORDER: &str = "ORDER BY language IS NULL, language, label COLLATE NOCASE, created_at, id";

pub async fn get(db: &SqlitePool, id: &str) -> sqlx::Result<Option<SubtitleRow>> {
    sqlx::query_as("SELECT * FROM subtitles WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
}

pub async fn rows_for_file(db: &SqlitePool, file_id: &str) -> sqlx::Result<Vec<SubtitleRow>> {
    sqlx::query_as(&format!(
        "SELECT * FROM subtitles WHERE file_id = ? {ORDER}"
    ))
    .bind(file_id)
    .fetch_all(db)
    .await
}

/// A file's tracks in wire form.
pub async fn for_file(db: &SqlitePool, file_id: &str) -> sqlx::Result<Vec<Subtitle>> {
    Ok(rows_for_file(db, file_id)
        .await?
        .iter()
        .map(SubtitleRow::to_api)
        .collect())
}

/// Tracks of many files at once (one query per 500 files), keyed by file id.
pub async fn for_files(
    db: &SqlitePool,
    file_ids: &[&str],
) -> sqlx::Result<HashMap<String, Vec<Subtitle>>> {
    let mut out: HashMap<String, Vec<Subtitle>> = HashMap::new();
    for chunk in file_ids.chunks(500) {
        let mut q: QueryBuilder<Sqlite> =
            QueryBuilder::new("SELECT * FROM subtitles WHERE file_id IN (");
        let mut list = q.separated(", ");
        for id in chunk {
            list.push_bind(*id);
        }
        q.push(") ").push(ORDER);
        let rows: Vec<SubtitleRow> = q.build_query_as().fetch_all(db).await?;
        for r in rows {
            out.entry(r.file_id.clone()).or_default().push(r.to_api());
        }
    }
    Ok(out)
}

pub async fn count_for_file(db: &SqlitePool, file_id: &str) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM subtitles WHERE file_id = ?")
        .bind(file_id)
        .fetch_one(db)
        .await
}

pub async fn has_origin(db: &SqlitePool, file_id: &str, origin: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM subtitles WHERE file_id = ? AND origin = ?)")
        .bind(file_id)
        .bind(origin)
        .fetch_one(db)
        .await
}

pub struct NewSubtitle<'a> {
    pub id: &'a str,
    pub file_id: &'a str,
    pub label: &'a str,
    pub language: Option<&'a str>,
    pub origin: &'a str,
    pub vtt_path: &'a str,
    pub version: &'a str,
    pub source_path: Option<&'a str>,
    pub encoding: Option<&'a str>,
    pub created_by: Option<&'a str>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Insert {
    Done,
    /// The file already has [`MAX_PER_FILE`] tracks.
    Full,
    /// The file no longer exists.
    NoFile,
}

/// Inserts a track unless the file is gone or already has [`MAX_PER_FILE`] tracks. The
/// limit is checked in the same statement, so concurrent uploads cannot exceed it.
pub async fn insert(db: &SqlitePool, s: &NewSubtitle<'_>, now: i64) -> sqlx::Result<Insert> {
    let r = sqlx::query(
        "INSERT INTO subtitles (id, file_id, label, language, origin, vtt_path, version,
             source_path, encoding, created_by, created_at)
         SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?
         WHERE EXISTS (SELECT 1 FROM files WHERE id = ?)
           AND (SELECT COUNT(*) FROM subtitles WHERE file_id = ?) < ?",
    )
    .bind(s.id)
    .bind(s.file_id)
    .bind(s.label)
    .bind(s.language)
    .bind(s.origin)
    .bind(s.vtt_path)
    .bind(s.version)
    .bind(s.source_path)
    .bind(s.encoding)
    .bind(s.created_by)
    .bind(now)
    .bind(s.file_id)
    .bind(s.file_id)
    .bind(MAX_PER_FILE)
    .execute(db)
    .await;
    match r {
        Ok(r) if r.rows_affected() > 0 => Ok(Insert::Done),
        // The file may have been deleted between the check and the insert.
        Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => Ok(Insert::NoFile),
        Err(e) => Err(e),
        Ok(_) => {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM files WHERE id = ?)")
                    .bind(s.file_id)
                    .fetch_one(db)
                    .await?;
            Ok(if exists { Insert::Full } else { Insert::NoFile })
        }
    }
}

pub async fn update_meta(
    db: &SqlitePool,
    id: &str,
    label: &str,
    language: Option<&str>,
) -> sqlx::Result<bool> {
    let r = sqlx::query("UPDATE subtitles SET label = ?, language = ? WHERE id = ?")
        .bind(label)
        .bind(language)
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// After a re-decode: the new content version and the encoding used.
pub async fn update_content(
    db: &SqlitePool,
    id: &str,
    version: &str,
    encoding: &str,
) -> sqlx::Result<bool> {
    let r = sqlx::query("UPDATE subtitles SET version = ?, encoding = ? WHERE id = ?")
        .bind(version)
        .bind(encoding)
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn delete(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("DELETE FROM subtitles WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// Blob paths of every track of the given files, collected before a cascading delete.
pub async fn blobs_of_files(db: &SqlitePool, file_ids: &[&str]) -> sqlx::Result<Vec<String>> {
    let mut out = Vec::new();
    for chunk in file_ids.chunks(500) {
        let mut q: QueryBuilder<Sqlite> =
            QueryBuilder::new("SELECT * FROM subtitles WHERE file_id IN (");
        let mut list = q.separated(", ");
        for id in chunk {
            list.push_bind(*id);
        }
        q.push(")");
        let rows: Vec<SubtitleRow> = q.build_query_as().fetch_all(db).await?;
        out.extend(rows.iter().flat_map(|r| r.blobs().map(str::to_owned)));
    }
    Ok(out)
}
