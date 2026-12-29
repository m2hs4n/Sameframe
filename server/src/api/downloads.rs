//! `/downloads` (PROTOCOL §2.8). Everything needs `canDownload`; non-admins see and
//! manage only their own jobs, and in production mode admins too (PRODUCTION §5.4). Production mode
//! also limits the storage a job may fill and the unfinished jobs per user (§5.1).

use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Body;
use crate::auth::AuthUser;
use crate::db;
use crate::db::downloads::{DownloadRow, NewDownload};
use crate::downloads::check_url;
use crate::downloads::worker::{self, ytdlp_available};
use crate::downloads::ytdlp::{self, MISSING, QUALITIES};
use crate::entitlements;
use crate::error::{ApiError, ApiResult};
use crate::media::storage;
use crate::state::AppState;
use crate::util;

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_QUALITY: &str = "1080";
/// Unfinished jobs one user may have in production mode (PRODUCTION §5.1).
pub const MAX_UNFINISHED_PRODUCTION: i64 = 2;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/downloads", get(list).post(create))
        .route("/downloads/probe", post(probe))
        .route("/downloads/{id}", delete(remove))
        .route("/downloads/{id}/start", post(start))
        .route("/downloads/{id}/cancel", post(cancel))
        .route("/downloads/{id}/retry", post(retry))
}

fn require_download(auth: &AuthUser) -> ApiResult<()> {
    if auth.caps().download {
        Ok(())
    } else {
        Err(auth.entitlement.refusal(
            "Downloading from links needs a plan that includes downloads.",
            "You are not allowed to download from links.",
        ))
    }
}

fn require_ytdlp(state: &AppState) -> ApiResult<()> {
    if ytdlp_available(state) {
        Ok(())
    } else {
        Err(ApiError::bad_request(MISSING))
    }
}

/// Whose jobs the caller sees: `None` = everyone's (admins in private mode).
fn creator_filter<'a>(state: &AppState, auth: &'a AuthUser) -> Option<&'a str> {
    let all = auth.user.is_admin() && !state.config.mode.is_production();
    (!all).then_some(auth.user.id.as_str())
}

/// The unfinished-job limit for the caller's new or retried jobs (production mode; admins are
/// never limited).
fn unfinished_limit(state: &AppState, auth: &AuthUser) -> Option<i64> {
    (state.config.mode.is_production() && !auth.entitlement.is_unlimited())
        .then_some(MAX_UNFINISHED_PRODUCTION)
}

fn too_many_jobs() -> ApiError {
    ApiError::conflict(format!(
        "You can have at most {MAX_UNFINISHED_PRODUCTION} unfinished downloads. \
         Wait for one to finish or cancel it."
    ))
}

/// A job the caller may see (own, or any for admins in private mode).
async fn load(state: &AppState, auth: &AuthUser, id: &str) -> ApiResult<DownloadRow> {
    require_download(auth)?;
    db::downloads::get_for(&state.db, id, creator_filter(state, auth))
        .await?
        .ok_or_else(|| ApiError::not_found("No such download."))
}

async fn reply(state: &AppState, id: &str) -> ApiResult<Json<Value>> {
    let row = db::downloads::get(&state.db, id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such download."))?;
    state.events.download(&row.to_api(), row.created_by.clone());
    Ok(Json(json!({ "download": row.to_api() })))
}

async fn list(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<Value>> {
    require_download(&auth)?;
    let filter = creator_filter(&state, &auth);
    let jobs: Vec<_> = db::downloads::list(&state.db, filter)
        .await?
        .iter()
        .map(DownloadRow::to_api)
        .collect();
    Ok(Json(json!({ "downloads": jobs })))
}

#[derive(Deserialize)]
struct ProbeReq {
    url: String,
}

async fn probe(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<ProbeReq>,
) -> ApiResult<Json<Value>> {
    require_download(&auth)?;
    require_ytdlp(&state)?;
    let url = check_url(&req.url, state.config.allow_private_downloads)
        .await
        .map_err(ApiError::bad_request)?;
    let cache_dir = worker::cache_dir(&state);
    let _ = tokio::fs::create_dir_all(&cache_dir).await;
    let info = ytdlp::probe(
        &state.config.ytdlp_bin,
        ytdlp::probe_args(url.as_str(), None, &cache_dir),
        PROBE_TIMEOUT,
        &state.shutdown,
    )
    .await
    .map_err(|e| ApiError::bad_request(e.message()))?;
    if info.is_playlist {
        return Err(ApiError::bad_request(
            "Playlists are not supported; use a link to a single video.",
        ));
    }
    Ok(Json(json!({
        "title": info.title,
        "thumbnail": info.thumbnail,
        "duration": info.duration,
        "isVideo": info.is_video,
        "extractor": info.extractor,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateReq {
    url: String,
    #[serde(default)]
    folder_id: Option<String>,
    quality: Option<String>,
    start_at: Option<i64>,
    #[serde(default)]
    hold: bool,
    /// Fetch the subtitles the site offers (default true).
    subtitles: Option<bool>,
}

async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<CreateReq>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require_download(&auth)?;
    require_ytdlp(&state)?;
    let url = check_url(&req.url, state.config.allow_private_downloads)
        .await
        .map_err(ApiError::bad_request)?;
    if storage::headroom(&state.config, &state.config.data_dir) == Some(0) {
        return Err(ApiError::too_large(storage::DISK_FULL));
    }
    let quality = req.quality.as_deref().unwrap_or(DEFAULT_QUALITY);
    if !QUALITIES.contains(&quality) {
        return Err(ApiError::bad_request(
            "Quality must be best, 2160, 1440, 1080, 720 or 480.",
        ));
    }
    super::library::target_folder(&state, &auth, req.folder_id.as_deref()).await?;
    // The plan's storage must have room left (PRODUCTION §5.1); the worker caps the job at it.
    if let Some(limit) = auth.entitlement.storage_limit() {
        let used = entitlements::storage_used(&state.db, &state.downloads, &auth.user.id).await?;
        if used >= limit {
            return Err(ApiError::quota_exceeded(
                "Your storage is full. Delete some files or choose a bigger plan.",
            ));
        }
    }
    let now = util::now_ms();
    let (status, start_at) = match req.start_at {
        _ if req.hold => ("held", None),
        Some(at) if at > now => ("scheduled", Some(at)),
        _ => ("queued", None),
    };
    let id = util::new_id();
    let new = NewDownload {
        id: &id,
        url: url.as_str(),
        folder_id: req.folder_id.as_deref(),
        quality,
        status,
        start_at,
        created_by: &auth.user.id,
        subtitles: req.subtitles.unwrap_or(true),
    };
    if !db::downloads::insert(&state.db, &new, now, unfinished_limit(&state, &auth)).await? {
        return Err(too_many_jobs());
    }
    let res = reply(&state, &id).await?;
    state.downloads.wake();
    Ok((StatusCode::CREATED, res))
}

async fn start(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    load(&state, &auth, &id).await?;
    require_ytdlp(&state)?;
    if !db::downloads::start_now(&state.db, &id).await? {
        return Err(ApiError::conflict(
            "Only held or scheduled downloads can be started.",
        ));
    }
    let res = reply(&state, &id).await?;
    state.downloads.wake();
    Ok(res)
}

async fn cancel(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    load(&state, &auth, &id).await?;
    if !db::downloads::cancel(&state.db, &id, util::now_ms()).await? {
        return Err(ApiError::conflict("This download is not active."));
    }
    // Kills yt-dlp (and its children); the worker removes the partial files.
    state.downloads.cancel(&id);
    reply(&state, &id).await
}

async fn retry(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = load(&state, &auth, &id).await?;
    require_ytdlp(&state)?;
    if !db::downloads::retry(&state.db, &id, unfinished_limit(&state, &auth)).await? {
        if matches!(row.status.as_str(), "failed" | "cancelled")
            && unfinished_limit(&state, &auth).is_some()
        {
            return Err(too_many_jobs());
        }
        return Err(ApiError::conflict(
            "Only failed or cancelled downloads can be retried.",
        ));
    }
    let res = reply(&state, &id).await?;
    state.downloads.wake();
    Ok(res)
}

async fn remove(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let row = load(&state, &auth, &id).await?;
    if !db::downloads::delete(&state.db, &id).await? {
        return Err(ApiError::conflict(
            "Cancel this download before removing it.",
        ));
    }
    state.events.download_removed(&id, row.created_by);
    Ok(StatusCode::NO_CONTENT)
}
