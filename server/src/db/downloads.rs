//! `downloads` table (server-side download jobs).
//!
//! Worker updates are conditional on the job still being active, so a job cancelled from
//! the API is never resurrected by a worker that is just finishing.

use serde::Serialize;
use sqlx::{FromRow, SqlitePool};

use super::folders::user_ref;
use crate::room::protocol::UserRef;

#[derive(Debug, Clone, FromRow)]
pub struct DownloadRow {
    pub id: String,
    pub url: String,
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    pub folder_id: Option<String>,
    pub quality: String,
    pub status: String,
    pub progress: f64,
    pub speed: Option<f64>,
    pub eta: Option<f64>,
    pub error: Option<String>,
    pub file_id: Option<String>,
    pub start_at: Option<i64>,
    pub created_by: Option<String>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    /// Fetch the site's subtitles with the video.
    pub subtitles: bool,
    pub creator_name: Option<String>,
    pub creator_color: Option<String>,
}

/// The `DownloadJob` wire type.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJob {
    pub id: String,
    pub url: String,
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    pub folder_id: Option<String>,
    pub quality: String,
    pub status: String,
    pub progress: f64,
    pub speed: Option<f64>,
    pub eta: Option<f64>,
    pub error: Option<String>,
    pub file_id: Option<String>,
    pub start_at: Option<i64>,
    pub created_by: Option<UserRef>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub subtitles: bool,
}

impl DownloadRow {
    pub fn to_api(&self) -> DownloadJob {
        DownloadJob {
            id: self.id.clone(),
            url: self.url.clone(),
            title: self.title.clone(),
            thumbnail: self.thumbnail.clone(),
            folder_id: self.folder_id.clone(),
            quality: self.quality.clone(),
            status: self.status.clone(),
            progress: self.progress,
            speed: self.speed,
            eta: self.eta,
            error: self.error.clone(),
            file_id: self.file_id.clone(),
            start_at: self.start_at,
            created_by: user_ref(&self.created_by, &self.creator_name, &self.creator_color),
            created_at: self.created_at,
            started_at: self.started_at,
            finished_at: self.finished_at,
            subtitles: self.subtitles,
        }
    }

    pub fn is_active(&self) -> bool {
        ACTIVE.contains(&self.status.as_str())
    }
}

/// States `cancel` applies to.
pub const ACTIVE: &[&str] = &["held", "scheduled", "queued", "probing", "downloading"];
/// States a record may be deleted in.
pub const REMOVABLE: &[&str] = &["held", "scheduled", "completed", "failed", "cancelled"];

const SELECT: &str = "SELECT d.*, u.display_name AS creator_name, u.avatar_color AS creator_color
    FROM downloads d LEFT JOIN users u ON u.id = d.created_by";

/// Statuses a worker may still write over.
const RUNNING: &str = "('probing', 'downloading', 'processing')";

pub async fn get(db: &SqlitePool, id: &str) -> sqlx::Result<Option<DownloadRow>> {
    sqlx::query_as(&format!("{SELECT} WHERE d.id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await
}

/// A job of `created_by` (`None` = anybody's); others' jobs do not exist.
pub async fn get_for(
    db: &SqlitePool,
    id: &str,
    created_by: Option<&str>,
) -> sqlx::Result<Option<DownloadRow>> {
    sqlx::query_as(&format!(
        "{SELECT} WHERE d.id = ? AND (? IS NULL OR d.created_by = ?)"
    ))
    .bind(id)
    .bind(created_by)
    .bind(created_by)
    .fetch_optional(db)
    .await
}

/// Statuses of a job that has not finished (PRODUCTION §5.1: at most 2 per user).
const UNFINISHED: &str = "('held', 'scheduled', 'queued', 'probing', 'downloading', 'processing')";

/// Unfinished jobs of a user.
pub async fn count_unfinished(db: &SqlitePool, user_id: &str) -> sqlx::Result<i64> {
    sqlx::query_scalar(&format!(
        "SELECT COUNT(*) FROM downloads WHERE created_by = ? AND status IN {UNFINISHED}"
    ))
    .bind(user_id)
    .fetch_one(db)
    .await
}

/// Ids of a user's jobs that may still be running (to stop them).
pub async fn active_ids_of(db: &SqlitePool, user_id: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(&format!(
        "SELECT id FROM downloads WHERE created_by = ? AND status IN {UNFINISHED}"
    ))
    .bind(user_id)
    .fetch_all(db)
    .await
}

/// Cancels and deletes every job of a user (account deletion in production mode).
pub async fn delete_for_user(db: &SqlitePool, user_id: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM downloads WHERE created_by = ?")
        .bind(user_id)
        .execute(db)
        .await
        .map(|_| ())
}

/// Newest first; `created_by = None` lists everyone's jobs.
pub async fn list(db: &SqlitePool, created_by: Option<&str>) -> sqlx::Result<Vec<DownloadRow>> {
    sqlx::query_as(&format!(
        "{SELECT} WHERE ? IS NULL OR d.created_by = ? ORDER BY d.created_at DESC, d.id"
    ))
    .bind(created_by)
    .bind(created_by)
    .fetch_all(db)
    .await
}

pub struct NewDownload<'a> {
    pub id: &'a str,
    pub url: &'a str,
    pub folder_id: Option<&'a str>,
    pub quality: &'a str,
    pub status: &'a str,
    pub start_at: Option<i64>,
    pub created_by: &'a str,
    pub subtitles: bool,
}

/// Inserts a job unless its creator already has `max_unfinished` unfinished ones (atomic;
/// `None` = no limit). Returns whether it was inserted.
pub async fn insert(
    db: &SqlitePool,
    d: &NewDownload<'_>,
    now: i64,
    max_unfinished: Option<i64>,
) -> sqlx::Result<bool> {
    let r = sqlx::query(&format!(
        "INSERT INTO downloads (id, url, folder_id, quality, status, start_at, created_by,
             created_at, subtitles)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9
         WHERE ?10 IS NULL OR (SELECT COUNT(*) FROM downloads
                               WHERE created_by = ?7 AND status IN {UNFINISHED}) < ?10"
    ))
    .bind(d.id)
    .bind(d.url)
    .bind(d.folder_id)
    .bind(d.quality)
    .bind(d.status)
    .bind(d.start_at)
    .bind(d.created_by)
    .bind(now)
    .bind(d.subtitles)
    .bind(max_unfinished)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// `held`/`scheduled` → `queued`. False if the job was in another state.
pub async fn start_now(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "UPDATE downloads SET status = 'queued', start_at = NULL
         WHERE id = ? AND status IN ('held', 'scheduled')",
    )
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// Any active state → `cancelled`.
pub async fn cancel(db: &SqlitePool, id: &str, now: i64) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "UPDATE downloads SET status = 'cancelled', speed = NULL, eta = NULL, finished_at = ?
         WHERE id = ? AND status IN ('held', 'scheduled', 'queued', 'probing', 'downloading')",
    )
    .bind(now)
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// `failed`/`cancelled` → `queued`, with a clean slate; with `max_unfinished`, only while
/// the creator has fewer unfinished jobs.
pub async fn retry(db: &SqlitePool, id: &str, max_unfinished: Option<i64>) -> sqlx::Result<bool> {
    let r = sqlx::query(&format!(
        "UPDATE downloads SET status = 'queued', progress = 0, speed = NULL, eta = NULL,
             error = NULL, file_id = NULL, start_at = NULL, started_at = NULL, finished_at = NULL
         WHERE id = ?1 AND status IN ('failed', 'cancelled')
           AND (?2 IS NULL OR (SELECT COUNT(*) FROM downloads o
                               WHERE o.created_by = downloads.created_by
                                 AND o.status IN {UNFINISHED}) < ?2)"
    ))
    .bind(id)
    .bind(max_unfinished)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn delete(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "DELETE FROM downloads
         WHERE id = ? AND status IN ('held', 'scheduled', 'completed', 'failed', 'cancelled')",
    )
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// `scheduled` jobs whose time has come → `queued`; returns their ids.
pub async fn promote_scheduled(db: &SqlitePool, now: i64) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(
        "UPDATE downloads SET status = 'queued', start_at = NULL
         WHERE status = 'scheduled' AND start_at <= ? RETURNING id",
    )
    .bind(now)
    .fetch_all(db)
    .await
}

/// The earliest pending `start_at`.
pub async fn next_start_at(db: &SqlitePool) -> sqlx::Result<Option<i64>> {
    sqlx::query_scalar("SELECT MIN(start_at) FROM downloads WHERE status = 'scheduled'")
        .fetch_one(db)
        .await
}

/// Takes the oldest `queued` job and marks it `probing`.
pub async fn claim_next(db: &SqlitePool, now: i64) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar(
        "UPDATE downloads SET status = 'probing', started_at = ?, progress = 0, error = NULL
         WHERE id = (SELECT id FROM downloads WHERE status = 'queued'
                     ORDER BY created_at, id LIMIT 1)
         RETURNING id",
    )
    .bind(now)
    .fetch_optional(db)
    .await
}

/// After a restart: interrupted transfers start over; jobs whose file was already handed to
/// the processing pipeline (which resumes on its own) count as completed.
pub async fn reset_interrupted(db: &SqlitePool, now: i64) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE downloads SET status = 'queued', progress = 0, speed = NULL, eta = NULL
         WHERE status IN ('probing', 'downloading')",
    )
    .execute(db)
    .await?;
    sqlx::query(
        "UPDATE downloads SET status = 'completed', progress = 1, finished_at = ?
         WHERE status = 'processing'",
    )
    .bind(now)
    .execute(db)
    .await
    .map(|_| ())
}

pub async fn set_meta(
    db: &SqlitePool,
    id: &str,
    title: Option<&str>,
    thumbnail: Option<&str>,
) -> sqlx::Result<bool> {
    let r = sqlx::query(&format!(
        "UPDATE downloads SET title = COALESCE(?, title), thumbnail = COALESCE(?, thumbnail)
         WHERE id = ? AND status IN {RUNNING}"
    ))
    .bind(title)
    .bind(thumbnail)
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn set_progress(
    db: &SqlitePool,
    id: &str,
    progress: f64,
    speed: Option<f64>,
    eta: Option<f64>,
) -> sqlx::Result<bool> {
    let r = sqlx::query(&format!(
        "UPDATE downloads SET status = 'downloading', progress = ?, speed = ?, eta = ?
         WHERE id = ? AND status IN {RUNNING}"
    ))
    .bind(progress)
    .bind(speed)
    .bind(eta)
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn set_processing(db: &SqlitePool, id: &str, file_id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query(&format!(
        "UPDATE downloads SET status = 'processing', progress = 1, speed = NULL, eta = NULL,
             file_id = ?
         WHERE id = ? AND status IN {RUNNING}"
    ))
    .bind(file_id)
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn complete(db: &SqlitePool, id: &str, now: i64) -> sqlx::Result<bool> {
    let r = sqlx::query(&format!(
        "UPDATE downloads SET status = 'completed', progress = 1, finished_at = ?
         WHERE id = ? AND status IN {RUNNING}"
    ))
    .bind(now)
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn fail(db: &SqlitePool, id: &str, error: &str, now: i64) -> sqlx::Result<bool> {
    let r = sqlx::query(&format!(
        "UPDATE downloads SET status = 'failed', error = ?, speed = NULL, eta = NULL,
             finished_at = ?
         WHERE id = ? AND status IN {RUNNING}"
    ))
    .bind(error)
    .bind(now)
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}
