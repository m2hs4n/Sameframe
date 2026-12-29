//! Shared application state handed to every handler.

use std::ops::Deref;
use std::sync::Arc;

use axum::http::HeaderValue;
use sqlx::SqlitePool;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::api::admin::ToolVersionCache;
use crate::api::uploads::UploadLocks;
use crate::auth::ratelimit::{LoginLimiter, WindowLimiter};
use crate::config::Config;
use crate::downloads::worker::Downloads;
use crate::events::EventBus;
use crate::room::registry::Registry;

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

pub struct Inner {
    pub config: Config,
    pub db: SqlitePool,
    /// Live rooms.
    pub rooms: Registry,
    pub login_limiter: LoginLimiter,
    /// `POST /auth/signup`: 5 per IP per hour (PRODUCTION §3.1).
    pub signup_limiter: WindowLimiter,
    /// `POST /billing/redeem`: 10 per user per 10 minutes (PRODUCTION §7.3).
    pub redeem_limiter: WindowLimiter,
    /// `POST /guest/:token`: 10 joins per IP per 10 minutes (PRODUCTION §3.3).
    pub guest_limiter: WindowLimiter,
    /// Wrong current passwords (e-mail change, password change, account deletion): 10 per
    /// user per 5 minutes; only failures count.
    pub password_limiter: WindowLimiter,
    /// Outbound HTTP (YouTube oEmbed only).
    pub http: reqwest::Client,
    /// The `Content-Security-Policy` header value (includes hashes of the SPA's inline scripts).
    pub csp: HeaderValue,
    /// Library and download events for `GET /api/events`.
    pub events: EventBus,
    /// Cancelled when the server shuts down; background work and long responses stop.
    pub shutdown: CancellationToken,
    /// Background jobs (processing, downloads), awaited on shutdown.
    pub tasks: TaskTracker,
    /// `SAMEFRAME_PROCESS_CONCURRENCY` slots for ffmpeg work.
    pub process_slots: Semaphore,
    pub upload_locks: UploadLocks,
    /// Versions of ffmpeg and yt-dlp for `GET /admin/stats`.
    pub tool_versions: ToolVersionCache,
    pub downloads: Downloads,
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
