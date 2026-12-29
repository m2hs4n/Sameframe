//! Sameframe server: a self-hosted, account-based "watch together" service.
//!
//! See `docs/ARCHITECTURE.md` for the design and `docs/PROTOCOL.md` for the wire contract.

pub mod api;
pub mod auth;
pub mod billing;
pub mod config;
pub mod db;
pub mod demo;
pub mod downloads;
pub mod entitlements;
pub mod error;
pub mod events;
pub mod exec;
pub mod guests;
pub mod housekeeping;
pub mod ice;
pub mod media;
pub mod room;
pub mod security;
pub mod site;
pub mod state;
pub mod stripe;
pub mod util;
pub mod web;

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use axum::Router;
use axum::middleware::from_fn_with_state;
use axum::serve::ListenerExt;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::config::Config;
use crate::room::registry::{CallSettings, Registry};
use crate::state::{AppState, Inner};

/// How long live rooms get to close their sockets and flush state on shutdown.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
const JANITOR_INTERVAL: Duration = Duration::from_secs(15 * 60);
const HOURLY: Duration = Duration::from_secs(60 * 60);

/// Opens the database, bootstraps the admin and assembles the router.
pub async fn build(config: Config) -> anyhow::Result<(Router, AppState)> {
    // `ring` keeps the build free of C/CMake toolchains; outbound TLS is only used for
    // YouTube oEmbed, where post-quantum key exchange (the reason for the deprecation)
    // does not matter. Only the first install wins, so a repeated call is harmless.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    tokio::fs::create_dir_all(&config.data_dir)
        .await
        .with_context(|| format!("creating data dir {}", config.data_dir.display()))?;
    let db = db::connect(&config.db_path()).await?;
    auth::bootstrap::ensure_admin(&db, &config).await?;

    let http = reqwest::Client::builder()
        .user_agent(concat!("Sameframe/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::limited(3))
        .build()
        .context("building HTTP client")?;
    let spa = Arc::new(web::Spa::new(&config.static_dir));
    let csp = security::content_security_policy(&spa.inline_script_hashes());

    for dir in [config.media_dir(), config.thumbs_dir(), config.tmp_dir()] {
        tokio::fs::create_dir_all(&dir)
            .await
            .with_context(|| format!("creating {}", dir.display()))?;
    }
    media::process::clean_tmp(&config.tmp_dir()).await;

    let state = AppState::new(Inner {
        rooms: Registry::new(
            db.clone(),
            http.clone(),
            CallSettings {
                max: config.call_max,
                ice: config.ice.clone(),
            },
            config.mode,
        ),
        login_limiter: Default::default(),
        signup_limiter: auth::ratelimit::WindowLimiter::new(5, 60 * 60 * 1000),
        redeem_limiter: auth::ratelimit::WindowLimiter::new(10, 10 * 60 * 1000),
        guest_limiter: auth::ratelimit::WindowLimiter::new(10, 10 * 60 * 1000),
        password_limiter: auth::ratelimit::WindowLimiter::new(
            auth::ratelimit::MAX_ATTEMPTS,
            auth::ratelimit::WINDOW_MS,
        ),
        events: events::EventBus::new(config.mode.is_production()),
        shutdown: CancellationToken::new(),
        tasks: TaskTracker::new(),
        process_slots: Semaphore::new(config.process_concurrency),
        upload_locks: Default::default(),
        tool_versions: Default::default(),
        downloads: Default::default(),
        config,
        db,
        http,
        csp,
    });
    media::process::resume_pending(&state).await?;
    downloads::worker::start(&state).await?;
    spawn_janitor(state.clone());
    spawn_hourly(state.clone());

    // Every route, including ones added later, passes the guest guard (PRODUCTION §3.3): it is
    // a route layer so that it sees the matched route.
    let api = api::router(state.config.mode)
        .route_layer(from_fn_with_state(state.clone(), auth::guard::guest_guard))
        .layer(from_fn_with_state(state.clone(), security::origin_guard));
    let router = Router::new()
        .nest("/api", api)
        .fallback(move |req| spa.clone().serve(req))
        .layer(from_fn_with_state(
            state.clone(),
            security::security_headers,
        ))
        .with_state(state.clone());
    Ok((router, state))
}

/// Serves until `shutdown` resolves, then closes live rooms and the database.
pub async fn serve(
    listener: TcpListener,
    router: Router,
    state: AppState,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let rooms = state.rooms.clone();
    let shutdown_token = state.shutdown.clone();
    let listener = listener.tap_io(|tcp| {
        // Small realtime messages must not wait for Nagle's algorithm.
        let _ = tcp.set_nodelay(true);
    });
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown.await;
        tracing::info!("shutting down");
        // Ends SSE streams and media responses, stops workers and kills external tools.
        shutdown_token.cancel();
        rooms.shutdown(SHUTDOWN_GRACE).await;
    })
    .await
    .context("server error")?;
    state.shutdown.cancel();
    state.tasks.close();
    if tokio::time::timeout(SHUTDOWN_GRACE, state.tasks.wait())
        .await
        .is_err()
    {
        tracing::warn!("background jobs did not stop in time");
    }
    state.db.close().await;
    Ok(())
}

/// Periodic cleanup: expired sessions, stale login-limiter entries, abandoned uploads.
fn spawn_janitor(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(JANITOR_INTERVAL);
        loop {
            tick.tick().await;
            if state.db.is_closed() {
                break;
            }
            let now = util::now_ms();
            state.login_limiter.prune(now);
            state.signup_limiter.prune(now);
            state.redeem_limiter.prune(now);
            state.guest_limiter.prune(now);
            state.password_limiter.prune(now);
            match db::sessions::delete_expired(&state.db, now).await {
                Ok(0) => {}
                Ok(n) => tracing::debug!(sessions = n, "removed expired sessions"),
                Err(e) => tracing::warn!(error = %e, "session cleanup failed"),
            }
            if let Err(e) = api::uploads::clean_stale(&state).await {
                tracing::warn!(error = %e, "upload cleanup failed");
            }
        }
    });
}

/// Housekeeping once an hour (see [`housekeeping::hourly`]).
fn spawn_hourly(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(HOURLY);
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                () = state.shutdown.cancelled() => break,
            }
            if state.db.is_closed() {
                break;
            }
            housekeeping::hourly(&state, util::now_ms()).await;
        }
    });
}
