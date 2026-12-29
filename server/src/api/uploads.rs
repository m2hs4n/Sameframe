//! Resumable uploads (PROTOCOL §2.7, ARCHITECTURE §8.1).
//!
//! create → `PATCH` raw chunks at the server's offset → complete. Chunks are streamed
//! straight into `<data>/tmp/upload-<id>`; a per-upload lock serialises concurrent PATCHes
//! so two tabs (or a retry racing the original) can never interleave writes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use axum::body::Body as RawBody;
use axum::extract::{Path, Query, State};
use axum::http::header::CONTENT_LENGTH;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncSeekExt, AsyncWriteExt, BufWriter};

use super::Body;
use crate::auth::AuthUser;
use crate::db;
use crate::db::uploads::{NewUpload, UploadRow};
use crate::entitlements;
use crate::error::{ApiError, ApiResult};
use crate::media::process::{self, Job};
use crate::media::resolve::AUDIO_EXT;
use crate::media::{names, storage};
use crate::state::AppState;
use crate::util;

/// Recommended chunk size.
pub const CHUNK_SIZE: u64 = 8 * 1024 * 1024;
/// Largest accepted chunk.
pub const MAX_CHUNK: u64 = 64 * 1024 * 1024;
/// Unfinished uploads one user may have at a time.
pub const MAX_OPEN_PER_USER: i64 = 20;
/// Uploads untouched for this long are deleted by the janitor.
pub const STALE_AFTER: Duration = Duration::from_secs(24 * 3600);
const WRITE_BUFFER: usize = 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/uploads", post(create))
        .route("/uploads/{id}", get(show).patch(append).delete(cancel))
        .route("/uploads/{id}/complete", post(complete))
}

/// One async mutex per upload id, alive while anyone holds it.
#[derive(Default)]
pub struct UploadLocks(Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>);

impl UploadLocks {
    pub fn get(&self, id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut map = self.0.lock().expect("upload lock map poisoned");
        map.retain(|_, w| w.strong_count() > 0);
        if let Some(lock) = map.get(id).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        map.insert(id.to_owned(), Arc::downgrade(&lock));
        lock
    }
}

fn tmp_file(state: &AppState, id: &str) -> std::path::PathBuf {
    storage::tmp_path(&state.config, &format!("upload-{id}"))
}

fn upload_json(u: &UploadRow) -> Value {
    json!({ "id": u.id, "received": u.received, "size": u.size, "chunkSize": CHUNK_SIZE })
}

/// The caller's upload. Others' uploads do not exist as far as the caller can tell.
async fn load(state: &AppState, auth: &AuthUser, id: &str) -> ApiResult<UploadRow> {
    db::uploads::get(&state.db, id, &auth.user.id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such upload."))
}

/// `413 quota_exceeded`: a file of `size` bytes does not fit in what is left.
fn does_not_fit(left: i64) -> ApiError {
    const MB: i64 = 1024 * 1024;
    ApiError::quota_exceeded(format!(
        "This file does not fit in your storage ({} MB free).",
        left.max(0) / MB
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateUpload {
    name: String,
    size: i64,
    #[serde(default)]
    folder_id: Option<String>,
}

async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<CreateUpload>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    if !auth.caps().upload {
        return Err(auth.entitlement.refusal(
            "Uploading needs a plan with storage.",
            "You are not allowed to upload files.",
        ));
    }
    let name = names::validate_name(&req.name).map_err(ApiError::bad_request)?;
    if req.size <= 0 {
        return Err(ApiError::bad_request("The file is empty."));
    }
    let size = req.size as u64;
    if size > state.config.max_upload_bytes() {
        return Err(ApiError::too_large(format!(
            "Files may be at most {} MB.",
            state.config.max_upload_mb
        )));
    }
    super::library::target_folder(&state, &auth, req.folder_id.as_deref()).await?;
    // The plan's storage (PRODUCTION §5.1): the per-file cap is what is left of it.
    let quota = auth.entitlement.storage_limit();
    let downloading = state.downloads.bytes_of(&auth.user.id);
    if let Some(limit) = quota {
        let used = entitlements::storage_used(&state.db, &state.downloads, &auth.user.id).await?;
        if used.saturating_add(req.size) > limit {
            return Err(does_not_fit(limit - used));
        }
    }
    tokio::fs::create_dir_all(state.config.tmp_dir())
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    // Bytes promised to every open upload count as used already.
    let reserved = db::uploads::outstanding_bytes(&state.db).await?;
    if storage::headroom(&state.config, &state.config.tmp_dir())
        .is_some_and(|room| room < reserved.saturating_add(size))
    {
        return Err(ApiError::too_large(
            "There is not enough free disk space on the server.",
        ));
    }

    let id = util::new_id();
    let tmp = tmp_file(&state, &id);
    tokio::fs::File::create(&tmp)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    let now = util::now_ms();
    let new = NewUpload {
        id: &id,
        user_id: &auth.user.id,
        folder_id: req.folder_id.as_deref(),
        name: &name,
        size: req.size,
    };
    let inserted =
        db::uploads::insert(&state.db, &new, now, MAX_OPEN_PER_USER, quota, downloading).await;
    if !matches!(inserted, Ok(true)) {
        storage::remove_quietly(&tmp).await;
        inserted?;
        // Refused atomically: too many open uploads, or a concurrent one took the space.
        if db::uploads::count_for_user(&state.db, &auth.user.id).await? < MAX_OPEN_PER_USER {
            let used =
                entitlements::storage_used(&state.db, &state.downloads, &auth.user.id).await?;
            return Err(does_not_fit(quota.unwrap_or(0) - used));
        }
        return Err(ApiError::rate_limited(format!(
            "You have {MAX_OPEN_PER_USER} unfinished uploads. Finish or cancel some first."
        )));
    }
    let row = load(&state, &auth, &id).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "upload": upload_json(&row) })),
    ))
}

async fn show(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = load(&state, &auth, &id).await?;
    Ok(Json(json!({ "upload": upload_json(&row) })))
}

#[derive(Deserialize)]
struct OffsetQuery {
    offset: Option<i64>,
}

/// `409` carrying the server's offset in the message and in `Upload-Offset`.
fn offset_mismatch(received: i64) -> Response {
    let mut res = ApiError::conflict(received.to_string()).into_response();
    res.headers_mut()
        .insert("upload-offset", HeaderValue::from(received));
    res
}

async fn append(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<OffsetQuery>,
    headers: HeaderMap,
    body: RawBody,
) -> ApiResult<Response> {
    load(&state, &auth, &id).await?;
    let lock = state.upload_locks.get(&id);
    let _guard = lock.lock().await;
    // Re-read under the lock: a concurrent PATCH may have moved the offset.
    let row = load(&state, &auth, &id).await?;
    let offset = q
        .offset
        .ok_or_else(|| ApiError::bad_request("The offset query parameter is required."))?;
    if offset != row.received {
        return Ok(offset_mismatch(row.received));
    }
    let remaining = (row.size - row.received) as u64;
    let declared = headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if let Some(len) = declared {
        if len > MAX_CHUNK {
            return Err(chunk_too_large());
        }
        if len > remaining {
            return Err(past_end());
        }
    }
    // Never write into the free-space floor (a chunk of unknown length needs some room).
    if storage::headroom(&state.config, &state.config.tmp_dir())
        .is_some_and(|room| room < declared.unwrap_or(1).max(1))
    {
        return Err(ApiError::too_large(storage::DISK_FULL));
    }

    let path = tmp_file(&state, &id);
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    // Drop any tail an interrupted write left behind, then append at the offset.
    let start = row.received as u64;
    file.set_len(start).await.map_err(|e| anyhow::anyhow!(e))?;
    file.seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    let mut out = BufWriter::with_capacity(WRITE_BUFFER, file);

    let mut written: u64 = 0;
    let mut refused = None;
    let mut interrupted = false;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                // The client went away: keep what arrived so it can resume from there.
                tracing::debug!(upload = %id, error = %e, "upload chunk interrupted");
                interrupted = true;
                break;
            }
        };
        let n = chunk.len() as u64;
        if written + n > MAX_CHUNK {
            refused = Some(chunk_too_large());
            break;
        }
        if written + n > remaining {
            refused = Some(past_end());
            break;
        }
        out.write_all(&chunk)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;
        written += n;
    }
    out.flush().await.map_err(|e| anyhow::anyhow!(e))?;
    let file = out.into_inner();

    if let Some(err) = refused {
        // A refused chunk is discarded entirely.
        file.set_len(start).await.map_err(|e| anyhow::anyhow!(e))?;
        return Err(err);
    }
    let received = row.received + written as i64;
    db::uploads::set_received(&state.db, &id, received, util::now_ms()).await?;
    if interrupted {
        return Err(ApiError::bad_request("The upload was interrupted."));
    }
    Ok(Json(json!({ "received": received })).into_response())
}

fn chunk_too_large() -> ApiError {
    ApiError::too_large("Chunks may be at most 64 MiB.")
}

fn past_end() -> ApiError {
    ApiError::bad_request("That chunk goes past the end of the file.")
}

/// A provisional type from the name; ffprobe decides for real during processing.
fn guess_kind(name: &str) -> &'static str {
    match names::extension(name) {
        Some(ext) if AUDIO_EXT.contains(&ext.as_str()) => "audio",
        _ => "video",
    }
}

async fn complete(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    load(&state, &auth, &id).await?;
    let lock = state.upload_locks.get(&id);
    let _guard = lock.lock().await;
    let row = load(&state, &auth, &id).await?;
    if row.received != row.size {
        return Err(ApiError::conflict(format!(
            "The upload is incomplete: {} of {} bytes received.",
            row.received, row.size
        )));
    }

    let file_id = util::new_id();
    // A neutral name until ffprobe has decided what this is: the user's extension must not
    // steer which demuxer reads it. Processing renames it after the detected container.
    let rel = storage::blob_rel(&file_id, "bin");
    let dst = storage::blob_path(&state.config, &rel);
    storage::ensure_parent(&dst)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    tokio::fs::rename(tmp_file(&state, &id), &dst)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    let new = db::files::NewFile {
        id: &file_id,
        folder_id: row.folder_id.as_deref(),
        name: &row.name,
        storage_path: &rel,
        size: row.size,
        mime: "application/octet-stream",
        kind: guess_kind(&row.name),
        owner_id: Some(&auth.user.id),
        source: "upload",
        source_url: None,
    };
    let inserted = db::files::insert(&state.db, &new, util::now_ms()).await;
    if let Err(e) = inserted {
        storage::remove_quietly(&dst).await;
        return Err(e.into());
    }
    db::uploads::delete(&state.db, &id).await?;

    let file = db::files::get(&state.db, &file_id)
        .await?
        .ok_or_else(ApiError::internal)?;
    let api = file.api(&state.db).await?;
    state.events.file(&api);
    process::enqueue(&state, file_id, Job::Ingest);
    Ok(Json(json!({ "file": api })))
}

async fn cancel(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    load(&state, &auth, &id).await?;
    let lock = state.upload_locks.get(&id);
    let _guard = lock.lock().await;
    db::uploads::delete(&state.db, &id).await?;
    storage::remove_quietly(&tmp_file(&state, &id)).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Janitor: deletes uploads idle for [`STALE_AFTER`] and temp files without an upload.
pub async fn clean_stale(state: &AppState) -> sqlx::Result<()> {
    let now = util::now_ms();
    let cutoff = now - STALE_AFTER.as_millis() as i64;
    let stale = db::uploads::delete_stale(&state.db, cutoff).await?;
    for id in &stale {
        storage::remove_quietly(&tmp_file(state, id)).await;
    }
    if !stale.is_empty() {
        tracing::info!(uploads = stale.len(), "removed stale uploads");
    }

    // Orphans (e.g. the user was deleted); only old ones, so a brand-new upload whose row
    // is being written right now is never touched.
    let known: std::collections::HashSet<String> =
        db::uploads::all_ids(&state.db).await?.into_iter().collect();
    let Ok(mut dir) = tokio::fs::read_dir(state.config.tmp_dir()).await else {
        return Ok(());
    };
    while let Ok(Some(entry)) = dir.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_prefix("upload-") else {
            continue;
        };
        let old = entry
            .metadata()
            .await
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(3600));
        if old && !known.contains(id) {
            storage::remove_quietly(&entry.path()).await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_are_shared_and_released() {
        let locks = UploadLocks::default();
        let a = locks.get("x");
        let b = locks.get("x");
        assert!(Arc::ptr_eq(&a, &b));
        drop((a, b));
        let _c = locks.get("y");
        assert_eq!(locks.0.lock().unwrap().len(), 1);
    }

    #[test]
    fn kinds() {
        assert_eq!(guess_kind("song.MP3"), "audio");
        assert_eq!(guess_kind("movie.mkv"), "video");
        assert_eq!(guess_kind("noext"), "video");
    }
}
