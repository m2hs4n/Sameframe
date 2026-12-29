//! Cross-cutting HTTP security: Origin checks, security headers, client IP.

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::header::{
    CONTENT_SECURITY_POLICY, HOST, ORIGIN, REFERRER_POLICY, UPGRADE, X_CONTENT_TYPE_OPTIONS,
    X_FRAME_OPTIONS,
};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::config::Config;
use crate::error::ApiError;
use crate::state::AppState;

/// Builds the CSP. `script_hashes` are `'sha256-…'` sources for the SPA's inline scripts.
pub fn content_security_policy(script_hashes: &[String]) -> HeaderValue {
    let mut script_src = String::from("'self' https://www.youtube.com https://s.ytimg.com");
    for h in script_hashes {
        script_src.push(' ');
        script_src.push_str(h);
    }
    // `http:` in img/media/connect-src: on a plain-http deployment (LAN, no TLS) direct
    // `http://` video links, thumbnails and HLS playlists/segments (fetched by hls.js via
    // XHR/fetch, hence connect-src) must load. On https deployments the browser's
    // mixed-content rules block them regardless of this policy, so it costs nothing there.
    // `'self'` in connect-src covers the same-origin `ws:`/`wss:` room socket and SSE.
    // Styles: `style=""` attributes (set by Svelte and the UI library) need 'unsafe-inline',
    // but `<style>` elements may only come from our own stylesheets (style-src-elem).
    // media-src `blob:` is hls.js's MediaSource; hls.js's ESM build runs no worker, and the
    // app uses no `data:`/`blob:` images or fonts.
    let csp = format!(
        "default-src 'self'; \
         script-src {script_src}; \
         style-src 'self' 'unsafe-inline'; \
         style-src-elem 'self'; \
         img-src 'self' https: http:; \
         media-src 'self' blob: https: http:; \
         connect-src 'self' https: http:; \
         font-src 'self'; \
         worker-src 'self'; \
         frame-src https://www.youtube.com https://www.youtube-nocookie.com; \
         object-src 'none'; \
         base-uri 'self'; \
         form-action 'self'; \
         frame-ancestors 'none'"
    );
    HeaderValue::from_str(&csp).expect("CSP is valid ASCII")
}

/// Adds security headers to every response that does not already set them.
pub async fn security_headers(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.entry(CONTENT_SECURITY_POLICY)
        .or_insert_with(|| state.csp.clone());
    h.entry(X_CONTENT_TYPE_OPTIONS)
        .or_insert(HeaderValue::from_static("nosniff"));
    h.entry(REFERRER_POLICY)
        .or_insert(HeaderValue::from_static("same-origin"));
    h.entry(X_FRAME_OPTIONS)
        .or_insert(HeaderValue::from_static("DENY"));
    h.entry(PERMISSIONS_POLICY)
        .or_insert(HeaderValue::from_static(PERMISSIONS_POLICY_VALUE));
    res
}

/// `Permissions-Policy` header name (not in `http`'s constants).
pub const PERMISSIONS_POLICY: &str = "permissions-policy";
/// Calls need the camera and microphone on our own origin; screen capture and location
/// are never used.
pub const PERMISSIONS_POLICY_VALUE: &str =
    "camera=(self), microphone=(self), display-capture=(), geolocation=()";

fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    headers
        .get(UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
}

/// Whether the request's `Origin` is acceptable. With `SAMEFRAME_PUBLIC_URL` set it must
/// equal that origin; otherwise its host must equal the request's `Host`.
pub fn origin_allowed(config: &Config, headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(ORIGIN).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    if let Some(public) = &config.public_origin {
        return origin.eq_ignore_ascii_case(public);
    }
    let Some(authority) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    let forwarded = config
        .trust_proxy
        .then(|| headers.get("x-forwarded-host"))
        .flatten();
    let host = forwarded
        .or_else(|| headers.get(HOST))
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(str::trim);
    host.is_some_and(|h| h.eq_ignore_ascii_case(authority))
}

/// The Stripe webhook (PRODUCTION §7.4): Stripe sends no `Origin`; the request is
/// authenticated by its signature instead. Matched exactly, as mounted under `/api`.
pub const STRIPE_WEBHOOK_PATH: &str = "/billing/stripe/webhook";

fn is_origin_exempt(req: &Request) -> bool {
    let path = req.uri().path();
    *req.method() == Method::POST
        && (path == STRIPE_WEBHOOK_PATH || path.strip_prefix("/api") == Some(STRIPE_WEBHOOK_PATH))
}

/// Rejects state-changing requests and WebSocket upgrades from foreign origins (CSRF).
pub async fn origin_guard(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let state_changing = matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if (state_changing || is_websocket_upgrade(req.headers()))
        && !is_origin_exempt(&req)
        && !origin_allowed(&state.config, req.headers())
    {
        return ApiError::forbidden("Cross-origin request refused.").into_response();
    }
    next.run(req).await
}

/// The client's IP: the peer address, or with `SAMEFRAME_TRUST_PROXY` the last
/// `X-Forwarded-For` entry (the one appended by our own reverse proxy).
pub struct ClientIp(pub String);

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if state.config.trust_proxy
            && let Some(ip) = parts
                .headers
                .get_all("x-forwarded-for")
                .iter()
                .filter_map(|v| v.to_str().ok())
                .flat_map(|v| v.split(','))
                .map(str::trim)
                .rfind(|s| !s.is_empty())
        {
            return Ok(ClientIp(ip.to_owned()));
        }
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip().to_string())
            .unwrap_or_else(|| "unknown".into());
        Ok(ClientIp(peer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn config(pairs: &[(&str, &str)]) -> Config {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|k| map.get(k).cloned()).unwrap()
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, v.parse().unwrap());
        }
        h
    }

    #[test]
    fn origin_matches_host() {
        let c = config(&[]);
        assert!(origin_allowed(
            &c,
            &headers(&[
                ("origin", "http://localhost:8080"),
                ("host", "localhost:8080")
            ])
        ));
        assert!(!origin_allowed(
            &c,
            &headers(&[
                ("origin", "http://evil.example"),
                ("host", "localhost:8080")
            ])
        ));
        assert!(!origin_allowed(&c, &headers(&[("host", "localhost:8080")])));
        assert!(!origin_allowed(
            &c,
            &headers(&[("origin", "null"), ("host", "localhost:8080")])
        ));
    }

    #[test]
    fn origin_with_public_url_and_proxy() {
        let c = config(&[("SAMEFRAME_PUBLIC_URL", "https://watch.example.com")]);
        assert!(origin_allowed(
            &c,
            &headers(&[
                ("origin", "https://watch.example.com"),
                ("host", "internal:8080")
            ])
        ));
        assert!(!origin_allowed(
            &c,
            &headers(&[
                ("origin", "http://internal:8080"),
                ("host", "internal:8080")
            ])
        ));
        let c = config(&[("SAMEFRAME_TRUST_PROXY", "true")]);
        assert!(origin_allowed(
            &c,
            &headers(&[
                ("origin", "https://watch.example.com"),
                ("host", "sameframe:8080"),
                ("x-forwarded-host", "watch.example.com")
            ])
        ));
    }

    #[test]
    fn csp_includes_hashes() {
        let v = content_security_policy(&["'sha256-abc'".into()]);
        let s = v.to_str().unwrap();
        assert!(s.contains(
            "script-src 'self' https://www.youtube.com https://s.ytimg.com 'sha256-abc';"
        ));
        assert!(s.contains("frame-ancestors 'none'"));
    }

    /// The exact policy the production walk (web/scripts/e2e/prod-walk.spec.ts) verified
    /// without violations; change it only together with that check.
    #[test]
    fn csp_is_exact() {
        let v = content_security_policy(&["'sha256-abc'".into()]);
        assert_eq!(
            v.to_str().unwrap(),
            "default-src 'self'; \
             script-src 'self' https://www.youtube.com https://s.ytimg.com 'sha256-abc'; \
             style-src 'self' 'unsafe-inline'; style-src-elem 'self'; \
             img-src 'self' https: http:; media-src 'self' blob: https: http:; \
             connect-src 'self' https: http:; font-src 'self'; worker-src 'self'; \
             frame-src https://www.youtube.com https://www.youtube-nocookie.com; \
             object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"
        );
        let s = v.to_str().unwrap();
        assert!(!s.contains("unsafe-eval"));
        assert!(!s.contains("script-src 'self' 'unsafe-inline'"));
    }
}
