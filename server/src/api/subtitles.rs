//! Subtitle tracks of library files (PROTOCOL §2.6 "Subtitles", ARCHITECTURE §16).
//!
//! Tracks are listed and managed through the file, in the caller's library scope (PRODUCTION
//! §5.4): the file's owner, `canManageLibrary` and admins add, rename, re-decode and delete
//! them (the rights of `PATCH /files/:id`). The `.vtt` bytes follow the rule of
//! `/files/:id/stream` (`stream::may_read`).

use axum::body::Body as RawBody;
use axum::extract::{Path, Query, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, ETAG, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use axum::routing::{get, put};
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};

use super::Body;
use super::library::{load_file, require_file_rights};
use super::stream::{may_read, none_match};
use crate::auth::AuthUser;
use crate::db;
use crate::db::subtitles::{MAX_PER_FILE, SubtitleRow};
use crate::error::{ApiError, ApiResult};
use crate::media::subtitles::{self, Format, NewTrack, SubError, lang, text};
use crate::media::{names, storage};
use crate::room::protocol::present;
use crate::state::AppState;

const IMMUTABLE: &str = "private, max-age=31536000, immutable";
const REVALIDATE: &str = "private, no-cache";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/files/{id}/subtitles", get(list).post(upload))
        .route(
            "/subtitles/{id}",
            get(serve_vtt).patch(update).delete(remove),
        )
        .route("/subtitles/{id}/encoding", put(set_encoding))
}

impl From<SubError> for ApiError {
    fn from(e: SubError) -> Self {
        match e {
            SubError::NoCues => ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "no_cues",
                "No subtitles could be read from this file.",
            ),
            SubError::Full => too_many(),
            SubError::NoFile => ApiError::not_found("No such file."),
            SubError::NoTools => ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "ffmpeg is not installed on this server.",
            ),
            SubError::Cancelled => ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "The server is shutting down.",
            ),
            SubError::Internal(e) => e.into(),
        }
    }
}

fn too_many() -> ApiError {
    ApiError::conflict(format!(
        "A file can have at most {MAX_PER_FILE} subtitle tracks."
    ))
}

fn parse_encoding(label: &str) -> ApiResult<&'static encoding_rs::Encoding> {
    text::encoding_for_label(label)
        .ok_or_else(|| ApiError::bad_request(format!("Unknown text encoding {:?}.", label.trim())))
}

fn parse_language(raw: &str) -> ApiResult<String> {
    lang::normalize_tag(raw).ok_or_else(|| {
        ApiError::bad_request("The language must be a language tag such as en, fa or pt-BR.")
    })
}

fn parse_label(raw: &str) -> ApiResult<String> {
    lang::validate_label(raw).map_err(ApiError::bad_request)
}

/// A track with its file, after checking the caller may change it.
async fn load_for_write(state: &AppState, auth: &AuthUser, id: &str) -> ApiResult<SubtitleRow> {
    let row = db::subtitles::get(&state.db, id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such subtitle track."))?;
    // Somebody else's track does not exist either.
    let file = load_file(state, auth, &row.file_id)
        .await
        .map_err(|_| ApiError::not_found("No such subtitle track."))?;
    require_file_rights(auth, &file)?;
    Ok(row)
}

/// Announces the change; a failure here must not fail the request that made it.
async fn announce(state: &AppState, file_id: &str) {
    if let Err(e) = subtitles::changed(state, file_id).await {
        tracing::warn!(file = file_id, error = %e, "could not announce subtitle change");
    }
}

async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let file = load_file(&state, &auth, &id).await?;
    let subtitles = db::subtitles::for_file(&state.db, &file.id).await?;
    Ok(Json(json!({ "subtitles": subtitles })))
}

#[derive(Deserialize)]
struct UploadQuery {
    filename: Option<String>,
    label: Option<String>,
    language: Option<String>,
    encoding: Option<String>,
}

fn body_too_large() -> ApiError {
    ApiError::too_large("Subtitle files may be at most 5 MB.")
}

/// Reads the request body, refusing it as soon as it exceeds the subtitle size cap.
async fn read_capped(headers: &HeaderMap, body: RawBody) -> ApiResult<Vec<u8>> {
    let cap = subtitles::MAX_UPLOAD_BYTES;
    let declared = headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > cap as u64) {
        return Err(body_too_large());
    }
    let mut out = Vec::with_capacity(declared.unwrap_or(0) as usize);
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| ApiError::bad_request("The upload was interrupted."))?;
        if out.len() + chunk.len() > cap {
            return Err(body_too_large());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

async fn upload(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<UploadQuery>,
    headers: HeaderMap,
    body: RawBody,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let file = load_file(&state, &auth, &id).await?;
    require_file_rights(&auth, &file)?;
    let filename = q
        .filename
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .ok_or_else(|| ApiError::bad_request("The filename query parameter is required."))?;
    let format = Format::from_filename(filename)
        .ok_or_else(|| ApiError::bad_request("Subtitle files must be .srt, .vtt, .ass or .ssa."))?;
    let forced = match q.encoding.as_deref().filter(|e| !e.trim().is_empty()) {
        Some(e) => Some(parse_encoding(e)?),
        None => None,
    };
    let language = match q.language.as_deref().filter(|l| !l.trim().is_empty()) {
        Some(l) => Some(parse_language(l)?),
        None => lang::guess_from_filename(filename),
    };
    let label = match q.label.as_deref().filter(|l| !l.trim().is_empty()) {
        Some(l) => parse_label(l)?,
        None => lang::default_label(language.as_deref(), names::stem(filename)),
    };
    // Refuse early; the insert checks the limit again atomically.
    if db::subtitles::count_for_file(&state.db, &file.id).await? >= MAX_PER_FILE {
        return Err(too_many());
    }
    let bytes = read_capped(&headers, body).await?;
    let track = NewTrack {
        file_id: &file.id,
        label,
        language,
        origin: db::subtitles::UPLOAD,
        created_by: Some(&auth.user.id),
        source: None,
    };
    let (row, encoding, preview) =
        subtitles::add_file(&state, &bytes, format, forced, track, true).await?;
    announce(&state, &file.id).await;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "subtitle": row.to_api(),
            "detectedEncoding": encoding.name(),
            "preview": preview,
        })),
    ))
}

#[derive(Deserialize)]
struct UpdateReq {
    label: Option<String>,
    #[serde(default, deserialize_with = "present")]
    language: Option<Option<String>>,
}

async fn update(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Body(req): Body<UpdateReq>,
) -> ApiResult<Json<Value>> {
    let row = load_for_write(&state, &auth, &id).await?;
    let label = match req.label.as_deref() {
        Some(l) => parse_label(l)?,
        None => row.label.clone(),
    };
    let language = match req.language {
        None => row.language.clone(),
        Some(None) => None,
        Some(Some(l)) if l.trim().is_empty() => None,
        Some(Some(l)) => Some(parse_language(&l)?),
    };
    if !db::subtitles::update_meta(&state.db, &id, &label, language.as_deref()).await? {
        return Err(ApiError::not_found("No such subtitle track."));
    }
    let row = db::subtitles::get(&state.db, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such subtitle track."))?;
    announce(&state, &row.file_id).await;
    Ok(Json(json!({ "subtitle": row.to_api() })))
}

#[derive(Deserialize)]
struct EncodingReq {
    encoding: String,
}

async fn set_encoding(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Body(req): Body<EncodingReq>,
) -> ApiResult<Json<Value>> {
    let row = load_for_write(&state, &auth, &id).await?;
    let encoding = parse_encoding(&req.encoding)?;
    if row.source_path.is_none() {
        return Err(ApiError::bad_request(
            "Only uploaded subtitle files can be decoded again.",
        ));
    }
    let (row, preview) = subtitles::redecode(&state, &row, encoding).await?;
    announce(&state, &row.file_id).await;
    Ok(Json(
        json!({ "subtitle": row.to_api(), "preview": preview }),
    ))
}

async fn remove(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let row = load_for_write(&state, &auth, &id).await?;
    if db::subtitles::delete(&state.db, &id).await? {
        let blobs: Vec<String> = row.blobs().map(str::to_owned).collect();
        subtitles::remove_blobs(&state, &blobs).await;
        announce(&state, &row.file_id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct VttQuery {
    v: Option<String>,
}

/// `GET /subtitles/:id.vtt` — whoever may stream the file (`stream::may_read`).
async fn serve_vtt(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(name): Path<String>,
    Query(q): Query<VttQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let missing = || ApiError::not_found("No such subtitle track.");
    let id = name.strip_suffix(".vtt").ok_or_else(missing)?;
    let row = db::subtitles::get(&state.db, id)
        .await?
        .ok_or_else(missing)?;
    let owner = db::files::owner_of(&state.db, &row.file_id)
        .await?
        .ok_or_else(missing)?;
    if !may_read(&state, &auth, &row.file_id, owner.as_deref(), false) {
        return Err(missing());
    }
    let etag = format!("\"{}\"", row.version);
    // A URL carrying the current version never changes; anything else revalidates.
    let cache = if q.v.as_deref() == Some(row.version.as_str()) {
        IMMUTABLE
    } else {
        REVALIDATE
    };
    let res = Response::builder()
        .header(CONTENT_TYPE, "text/vtt; charset=utf-8")
        .header(X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(CACHE_CONTROL, cache)
        .header(
            ETAG,
            HeaderValue::from_str(&etag).map_err(|e| anyhow::anyhow!(e))?,
        );
    if none_match(&headers, &etag) {
        return Ok(res
            .status(StatusCode::NOT_MODIFIED)
            .body(axum::body::Body::empty())
            .expect("valid response"));
    }
    let bytes = tokio::fs::read(storage::blob_path(&state.config, &row.vtt_path))
        .await
        .map_err(|e| {
            tracing::warn!(subtitle = id, error = %e, "subtitle blob missing");
            ApiError::not_found("This subtitle track is missing on the server.")
        })?;
    Ok(res
        .header(CONTENT_LENGTH, bytes.len())
        .body(axum::body::Body::from(bytes))
        .expect("valid response"))
}
