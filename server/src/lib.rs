//! Matinee server: a self-hosted, account-based "watch together" service.
//!
//! See `docs/ARCHITECTURE.md` for the design and `docs/PROTOCOL.md` for the wire contract.

pub mod api;
pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod media;
pub mod room;
pub mod security;
pub mod state;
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

use crate::config::Config;
use crate::room::registry::Registry;
use crate::state::{AppState, Inner};

/// How long live rooms get to close their sockets and flush state on shutdown.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
const JANITOR_INTERVAL: Duration = Duration::from_secs(15 * 60);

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
        .user_agent(concat!("Matinee/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::limited(3))
        .build()
        .context("building HTTP client")?;
    let spa = Arc::new(web::Spa::new(&config.static_dir));
    let csp = security::content_security_policy(&spa.inline_script_hashes());

    let state = AppState::new(Inner {
        rooms: Registry::new(db.clone(), http.clone()),
        login_limiter: Default::default(),
        config,
        db,
        http,
        csp,
    });
    spawn_janitor(state.clone());

    let api = api::router().layer(from_fn_with_state(state.clone(), security::origin_guard));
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
        rooms.shutdown(SHUTDOWN_GRACE).await;
    })
    .await
    .context("server error")?;
    state.db.close().await;
    Ok(())
}

/// Periodic cleanup: expired sessions and stale login-limiter entries.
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
            match db::sessions::delete_expired(&state.db, now).await {
                Ok(0) => {}
                Ok(n) => tracing::debug!(sessions = n, "removed expired sessions"),
                Err(e) => tracing::warn!(error = %e, "session cleanup failed"),
            }
        }
    });
}
