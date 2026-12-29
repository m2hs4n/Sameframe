//! Hourly housekeeping (both modes; the hosted-only parts check the mode):
//!
//! - guests without a live session are removed (HOSTED §3.3);
//! - hosted: demo rooms older than 24 hours are deleted (§6) and pending orders older than
//!   14 days are cancelled (§7.2).
//!
//! `now` is a parameter so that tests can run it as if time had passed.

use crate::state::AppState;
use crate::{billing, demo, guests};

pub async fn hourly(state: &AppState, now: i64) {
    match guests::cleanup(state, now).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(guests = n, "removed guests without a session"),
        Err(e) => tracing::warn!(error = %e, "guest cleanup failed"),
    }
    if !state.config.mode.is_hosted() {
        return;
    }
    match demo::delete_created_before(state, now - demo::LIFETIME_MS).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(rooms = n, "deleted old demo rooms"),
        Err(e) => tracing::warn!(error = %e, "demo room cleanup failed"),
    }
    match billing::cancel_stale_orders(&state.db, now).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(orders = n, "cancelled stale pending orders"),
        Err(e) => tracing::warn!(error = %e, "order cleanup failed"),
    }
}
