//! Library bytes: `GET /files/:id/stream`, `/download` and `/thumb` (ARCHITECTURE §8.3).
//!
//! Single byte ranges per RFC 9110 (Safari probes with `bytes=0-1` and insists on exact
//! `Content-Range`/`Content-Length`), `If-Range`, `ETag`/`If-None-Match`. Bodies are read
//! from disk in large chunks and never buffered whole.

use std::time::UNIX_EPOCH;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE,
    ETAG, IF_NONE_MATCH, IF_RANGE, LAST_MODIFIED, RANGE,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use axum::routing::get;
use futures_util::StreamExt;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use crate::auth::AuthUser;
use crate::db;
use crate::db::files::{FAILED, PROCESSING};
use crate::error::{ApiError, ApiResult};
use crate::media::storage;
use crate::state::AppState;

const CHUNK: usize = 256 * 1024;
const STREAM_CACHE: &str = "private, max-age=3600";
const THUMB_CACHE: &str = "private, max-age=31536000, immutable";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/files/{id}/stream", get(stream))
        .route("/files/{id}/download", get(download))
        .route("/files/{id}/thumb", get(thumb))
}

/// What a `Range` header asks for, resolved against the representation length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteRange {
    /// No (usable) range: send everything with `200`.
    Full,
    /// Inclusive `start..=end`, sent with `206`.
    Partial(u64, u64),
    /// `416` with `Content-Range: bytes */len`.
    Unsatisfiable,
}

/// Parses a `Range` header. Syntactically invalid or multi-range requests are ignored (the
/// whole representation is sent), as RFC 9110 allows.
pub fn parse_range(header: &str, len: u64) -> ByteRange {
    let header = header.trim();
    let Some((unit, spec)) = header.split_once('=') else {
        return ByteRange::Full;
    };
    if !unit.trim().eq_ignore_ascii_case("bytes") || spec.contains(',') {
        return ByteRange::Full;
    }
    let Some((first, last)) = spec.trim().split_once('-') else {
        return ByteRange::Full;
    };
    let (first, last) = (first.trim(), last.trim());
    let num = |s: &str| -> Option<u64> {
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    if first.is_empty() {
        // Suffix range: the last N bytes.
        return match num(last) {
            None => ByteRange::Full,
            Some(0) => ByteRange::Unsatisfiable,
            Some(_) if len == 0 => ByteRange::Unsatisfiable,
            Some(n) => ByteRange::Partial(len.saturating_sub(n), len - 1),
        };
    }
    let Some(start) = num(first) else {
        return ByteRange::Full;
    };
    let end = if last.is_empty() {
        None
    } else {
        match num(last) {
            Some(e) if e >= start => Some(e),
            _ => return ByteRange::Full,
        }
    };
    if start >= len {
        return ByteRange::Unsatisfiable;
    }
    ByteRange::Partial(start, end.map_or(len - 1, |e| e.min(len - 1)))
}

/// `If-None-Match` contains `etag` (weak comparison) or `*`.
pub(super) fn none_match(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get_all(IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .any(|t| t == "*" || t.strip_prefix("W/").unwrap_or(t) == etag)
}

/// Whether the `If-Range` precondition holds (strong ETag or exact date match).
fn if_range_holds(value: &str, etag: &str, last_modified: Option<&str>) -> bool {
    let value = value.trim();
    if value.starts_with('"') {
        value == etag
    } else if value.starts_with("W/") {
        false
    } else {
        last_modified == Some(value)
    }
}

fn header(v: &str) -> HeaderValue {
    HeaderValue::from_str(v).unwrap_or_else(|_| HeaderValue::from_static("invalid"))
}

/// `attachment` with an ASCII fallback name and the exact UTF-8 name (RFC 6266).
fn attachment(name: &str) -> HeaderValue {
    let fallback: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded = utf8_percent_encode(name, NON_ALPHANUMERIC);
    header(&format!(
        "attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}"
    ))
}

/// Who may read a library file's bytes (`stream`, `thumb`, `download`, subtitle tracks),
/// both modes (PRODUCTION §5.4):
///
/// a. its owner and admins;
/// b. in private mode, any account that is not a guest;
/// c. anyone connected to a room that is playing or has queued the file — never for a
///    `download` (attachment) on this ground alone.
///
/// Ground (c) reads the live rooms' published state in memory (no database access), so a
/// `Range` request costs one registry walk over the live rooms.
pub(super) fn may_read(
    state: &AppState,
    auth: &AuthUser,
    file_id: &str,
    owner: Option<&str>,
    attachment: bool,
) -> bool {
    let user = &auth.user;
    if user.is_admin() || owner == Some(user.id.as_str()) {
        return true;
    }
    if !state.config.mode.is_production() && !user.is_guest() {
        return true;
    }
    !attachment && state.rooms.plays_file_for(&user.id, file_id)
}

async fn stream(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    serve_file(&state, &auth, &id, &headers, false).await
}

async fn download(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    serve_file(&state, &auth, &id, &headers, true).await
}

async fn serve_file(
    state: &AppState,
    auth: &AuthUser,
    id: &str,
    headers: &HeaderMap,
    as_attachment: bool,
) -> ApiResult<Response> {
    let row = db::files::get(&state.db, id)
        .await?
        .filter(|f| may_read(state, auth, &f.id, f.owner_id.as_deref(), as_attachment))
        .ok_or_else(|| ApiError::not_found("No such file."))?;
    match row.status.as_str() {
        PROCESSING => return Err(ApiError::conflict("This file is still being processed.")),
        FAILED => return Err(ApiError::not_found("This file could not be processed.")),
        _ => {}
    }
    let path = storage::blob_path(&state.config, &row.storage_path);
    let mut file = tokio::fs::File::open(&path).await.map_err(|e| {
        tracing::warn!(file = id, error = %e, "library blob missing");
        ApiError::not_found("This file is missing on the server.")
    })?;
    let meta = file.metadata().await.map_err(|e| anyhow::anyhow!(e))?;
    let len = meta.len();
    let modified = meta.modified().ok();
    let mtime_ms = modified
        .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    let etag = format!("\"{id}-{len:x}-{mtime_ms:x}\"");
    let last_modified = modified.map(httpdate::fmt_http_date);

    let mut res = Response::builder()
        .header(ACCEPT_RANGES, "bytes")
        .header(ETAG, header(&etag))
        .header(CACHE_CONTROL, STREAM_CACHE);
    if let Some(lm) = &last_modified {
        res = res.header(LAST_MODIFIED, header(lm));
    }
    if none_match(headers, &etag) {
        return Ok(res
            .status(StatusCode::NOT_MODIFIED)
            .body(Body::empty())
            .expect("valid response"));
    }
    res = res.header(CONTENT_TYPE, header(&row.mime));
    if as_attachment {
        res = res.header(CONTENT_DISPOSITION, attachment(&row.name));
    }

    let range = match headers.get(RANGE).and_then(|v| v.to_str().ok()) {
        None => ByteRange::Full,
        Some(r) => {
            let precondition = headers
                .get(IF_RANGE)
                .and_then(|v| v.to_str().ok())
                .is_none_or(|v| if_range_holds(v, &etag, last_modified.as_deref()));
            if precondition {
                parse_range(r, len)
            } else {
                ByteRange::Full
            }
        }
    };

    let (status, start, count) = match range {
        ByteRange::Unsatisfiable => {
            return Ok(res
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(CONTENT_RANGE, header(&format!("bytes */{len}")))
                .header(CONTENT_LENGTH, 0)
                .body(Body::empty())
                .expect("valid response"));
        }
        ByteRange::Full => (StatusCode::OK, 0, len),
        ByteRange::Partial(s, e) => {
            res = res.header(CONTENT_RANGE, header(&format!("bytes {s}-{e}/{len}")));
            (StatusCode::PARTIAL_CONTENT, s, e - s + 1)
        }
    };
    if start > 0 {
        file.seek(std::io::SeekFrom::Start(start))
            .await
            .map_err(|e| anyhow::anyhow!(e))?;
    }
    // Ends early on shutdown so long-running media requests do not hold the server open.
    let body = ReaderStream::with_capacity(file.take(count), CHUNK)
        .take_until(state.shutdown.clone().cancelled_owned());
    Ok(res
        .status(status)
        .header(CONTENT_LENGTH, count)
        .body(Body::from_stream(body))
        .expect("valid response"))
}

async fn thumb(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let row = db::files::get(&state.db, &id)
        .await?
        .filter(|f| may_read(&state, &auth, &f.id, f.owner_id.as_deref(), false))
        .ok_or_else(|| ApiError::not_found("No such file."))?;
    let no_thumb = || ApiError::not_found("This file has no thumbnail.");
    let version = row.thumb_at.ok_or_else(no_thumb)?;
    let etag = format!("\"t{version:x}\"");
    let res = Response::builder()
        .header(ETAG, header(&etag))
        .header(CACHE_CONTROL, THUMB_CACHE);
    if none_match(&headers, &etag) {
        return Ok(res
            .status(StatusCode::NOT_MODIFIED)
            .body(Body::empty())
            .expect("valid response"));
    }
    // Thumbnails are a few kilobytes: read whole.
    let bytes = tokio::fs::read(storage::thumb_path(&state.config, &id))
        .await
        .map_err(|_| no_thumb())?;
    Ok(res
        .header(CONTENT_TYPE, "image/webp")
        .body(Body::from(bytes))
        .expect("valid response"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        use ByteRange::*;
        let len = 1000;
        assert_eq!(parse_range("bytes=0-1", len), Partial(0, 1));
        assert_eq!(parse_range("bytes=0-", len), Partial(0, 999));
        assert_eq!(parse_range("bytes=500-599", len), Partial(500, 599));
        assert_eq!(parse_range("bytes=900-5000", len), Partial(900, 999));
        assert_eq!(parse_range("bytes=999-", len), Partial(999, 999));
        assert_eq!(parse_range("bytes=-100", len), Partial(900, 999));
        assert_eq!(parse_range("bytes=-5000", len), Partial(0, 999));
        assert_eq!(parse_range(" Bytes = 10 - 20 ", len), Partial(10, 20));
        // Unsatisfiable.
        assert_eq!(parse_range("bytes=1000-", len), Unsatisfiable);
        assert_eq!(parse_range("bytes=1000-1001", len), Unsatisfiable);
        assert_eq!(parse_range("bytes=-0", len), Unsatisfiable);
        assert_eq!(parse_range("bytes=0-", 0), Unsatisfiable);
        assert_eq!(parse_range("bytes=-1", 0), Unsatisfiable);
        // Ignored: invalid syntax, other units, multiple ranges.
        for h in [
            "bytes=5-1",
            "bytes=a-b",
            "bytes=-",
            "bytes=+1-2",
            "bytes=1",
            "items=0-1",
            "bytes",
            "bytes=0-1,5-6",
            "",
        ] {
            assert_eq!(parse_range(h, len), Full, "{h}");
        }
    }

    #[test]
    fn preconditions() {
        let etag = "\"abc\"";
        let lm = "Tue, 15 Dec 2026 10:00:00 GMT";
        assert!(if_range_holds("\"abc\"", etag, Some(lm)));
        assert!(!if_range_holds("\"old\"", etag, Some(lm)));
        assert!(!if_range_holds("W/\"abc\"", etag, Some(lm)));
        assert!(if_range_holds(lm, etag, Some(lm)));
        assert!(!if_range_holds(
            "Mon, 14 Dec 2026 10:00:00 GMT",
            etag,
            Some(lm)
        ));

        let mut h = HeaderMap::new();
        assert!(!none_match(&h, etag));
        h.insert(IF_NONE_MATCH, "\"x\", W/\"abc\"".parse().unwrap());
        assert!(none_match(&h, etag));
    }

    #[test]
    fn content_disposition() {
        let v = attachment("Café \"night\".mp4");
        assert_eq!(
            v.to_str().unwrap(),
            "attachment; filename=\"Caf_ _night_.mp4\"; filename*=UTF-8''Caf%C3%A9%20%22night%22%2Emp4"
        );
    }
}
