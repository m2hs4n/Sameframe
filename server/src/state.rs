//! Shared application state handed to every handler.

use std::ops::Deref;
use std::sync::Arc;

use axum::http::HeaderValue;
use sqlx::SqlitePool;

use crate::auth::ratelimit::LoginLimiter;
use crate::config::Config;
use crate::room::registry::Registry;

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

pub struct Inner {
    pub config: Config,
    pub db: SqlitePool,
    /// Live rooms.
    pub rooms: Registry,
    pub login_limiter: LoginLimiter,
    /// Outbound HTTP (YouTube oEmbed only).
    pub http: reqwest::Client,
    /// The `Content-Security-Policy` header value (includes hashes of the SPA's inline scripts).
    pub csp: HeaderValue,
}

impl AppState {
    pub fn new(inner: Inner) -> Self {
        Self(Arc::new(inner))
    }
}

impl Deref for AppState {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}
