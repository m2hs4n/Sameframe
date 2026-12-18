//! Serves the built SPA from `SAMEFRAME_STATIC_DIR`: precompressed assets, long-lived caching
//! for fingerprinted files, `index.html` for client-side routes.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use tower::ServiceExt;
use tower_http::services::{ServeDir, ServeFile};

use crate::util;

const IMMUTABLE: &str = "public, max-age=31536000, immutable";
const REVALIDATE: &str = "no-cache";
/// SvelteKit puts content-hashed build output here.
const IMMUTABLE_PREFIX: &str = "/_app/immutable/";

#[derive(Clone)]
pub struct Spa {
    dir: Option<PathBuf>,
}

impl Spa {
    /// Checks the directory; a missing build only disables the UI, not the API.
    pub fn new(dir: &Path) -> Self {
        if dir.join("index.html").is_file() {
            Self {
                dir: Some(dir.to_owned()),
            }
        } else {
            tracing::warn!(
                dir = %dir.display(),
                "web app not found (no index.html); serving the API only"
            );
            Self { dir: None }
        }
    }

    /// `'sha256-…'` CSP sources for every inline `<script>` in `index.html`.
    pub fn inline_script_hashes(&self) -> Vec<String> {
        let Some(dir) = &self.dir else {
            return Vec::new();
        };
        match std::fs::read_to_string(dir.join("index.html")) {
            Ok(html) => inline_scripts(&html)
                .into_iter()
                .map(|s| {
                    let digest = util::sha256(s.as_bytes());
                    format!(
                        "'sha256-{}'",
                        base64::engine::general_purpose::STANDARD.encode(digest)
                    )
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub async fn serve(self: Arc<Self>, req: Request) -> Response {
        let path = req.uri().path().to_owned();
        if path == "/api" || path.starts_with("/api/") {
            return crate::api::not_found().await.into_response();
        }
        let Some(dir) = &self.dir else {
            return (StatusCode::NOT_FOUND, "Not found").into_response();
        };
        if !matches!(*req.method(), Method::GET | Method::HEAD) {
            return StatusCode::METHOD_NOT_ALLOWED.into_response();
        }

        let index = dir.join("index.html");
        let assets = ServeDir::new(dir)
            .precompressed_br()
            .precompressed_gzip()
            .append_index_html_on_directories(true);
        // Keep what conditional/compression negotiation needs for a possible second try.
        let headers = req.headers().clone();
        let mut res = match assets.oneshot(req).await {
            Ok(r) => r.map(Body::new),
            Err(e) => match e {},
        };

        let is_client_route =
            !path.starts_with("/_app/") && !path.rsplit('/').next().unwrap_or("").contains('.');
        if res.status() == StatusCode::NOT_FOUND && is_client_route {
            let mut fallback = Request::new(Body::empty());
            *fallback.headers_mut() = headers;
            res = match ServeFile::new(index)
                .precompressed_br()
                .precompressed_gzip()
                .oneshot(fallback)
                .await
            {
                Ok(r) => r.map(Body::new),
                Err(e) => match e {},
            };
        }

        let cache = if path.starts_with(IMMUTABLE_PREFIX) && res.status().is_success() {
            IMMUTABLE
        } else {
            REVALIDATE
        };
        res.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static(cache));
        res
    }
}

/// Bodies of `<script>` elements without a `src` attribute.
fn inline_scripts(html: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<script") {
        let after = &rest[start..];
        let Some(tag_end) = after.find('>') else {
            break;
        };
        let tag = &after[..tag_end];
        let body_start = start + tag_end + 1;
        let Some(close) = rest[body_start..].find("</script>") else {
            break;
        };
        let body = &rest[body_start..body_start + close];
        if !tag.contains("src=") && !body.is_empty() {
            out.push(body);
        }
        rest = &rest[body_start + close + "</script>".len()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_inline_scripts() {
        let html = r#"<html><head><script type="module" src="/a.js"></script>
            <script>console.log(1)</script></head><body>
            <script type="module">import("/x")</script><script></script></body></html>"#;
        assert_eq!(
            inline_scripts(html),
            vec!["console.log(1)", r#"import("/x")"#]
        );
    }
}
