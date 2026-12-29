//! The guest guard (PRODUCTION §3.3, §11): a guest session is deny-by-default.
//!
//! This is the one place that decides what a guest may call. It runs as a route layer over
//! the whole API (`lib.rs`), so every route — also one added later — passes it: a request
//! carrying a guest session gets `403` unless its matched route is on [`GUEST_ALLOWLIST`].
//! Room-scoped entries additionally require the guest's own room in the path. The file
//! routes on the list are further limited by the byte rule (`api::stream::may_read`,
//! ground c): only files the guest's room is playing or has queued.
//!
//! The guard resolves the session once and leaves the [`AuthUser`] in the request
//! extensions, where the extractor picks it up (no second lookup).

use axum::extract::rejection::RawPathParamsRejection;
use axum::extract::{MatchedPath, RawPathParams, Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::AuthUser;
use crate::error::ApiError;
use crate::state::AppState;

/// What a guest may do on an allowlisted route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestRule {
    /// Always (public routes and the guest's own account).
    Any,
    /// Only when the `{id}` path parameter is the guest's room.
    OwnRoom,
    /// Library bytes: the handler applies the byte rule (ground c).
    RoomFiles,
}

/// `(method, route as mounted under /api, rule)`. Everything else answers `403` to a guest.
pub const GUEST_ALLOWLIST: &[(&str, &str, GuestRule)] = &[
    // Public; the session is not used, but nothing here needs to be refused either.
    ("GET", "/health", GuestRule::Any),
    ("GET", "/meta", GuestRule::Any),
    ("GET", "/site", GuestRule::Any),
    ("GET", "/site/legal/{doc}", GuestRule::Any),
    // The guest link itself: the same guest comes back, another room's guest is replaced.
    ("GET", "/guest/{token}", GuestRule::Any),
    ("POST", "/guest/{token}", GuestRule::Any),
    // Stripe's webhook: authenticated by its signature, the session is never read.
    ("POST", "/billing/stripe/webhook", GuestRule::Any),
    // Their own session.
    ("GET", "/auth/me", GuestRule::Any),
    ("POST", "/auth/logout", GuestRule::Any),
    // Their room.
    ("GET", "/rooms/{id}", GuestRule::OwnRoom),
    ("GET", "/rooms/{id}/ws", GuestRule::OwnRoom),
    // What their room plays.
    ("GET", "/files/{id}/stream", GuestRule::RoomFiles),
    ("GET", "/files/{id}/thumb", GuestRule::RoomFiles),
    ("GET", "/subtitles/{id}", GuestRule::RoomFiles),
];

/// The rule for `method path` (path as mounted under `/api`), if it is allowlisted.
pub fn guest_rule(method: &Method, path: &str) -> Option<GuestRule> {
    GUEST_ALLOWLIST
        .iter()
        .find(|(m, p, _)| *m == method.as_str() && *p == path)
        .map(|(_, _, r)| *r)
}

fn refused() -> Response {
    ApiError::forbidden("Guests cannot do that. Sign in or create an account.").into_response()
}

/// The route layer. Requests without a session (or with an account session) pass through.
pub async fn guest_guard(
    State(state): State<AppState>,
    matched: Option<MatchedPath>,
    params: Result<RawPathParams, RawPathParamsRejection>,
    mut req: Request,
    next: Next,
) -> Response {
    let auth = match AuthUser::resolve(req.headers(), &state).await {
        Ok(Some(a)) => a,
        Ok(None) => return next.run(req).await,
        Err(e) => return e.into_response(),
    };
    if let Some(room) = auth.user.guest_room_id.as_deref() {
        let path = matched.as_ref().map_or("", |m| m.as_str());
        let path = path.strip_prefix("/api").unwrap_or(path);
        let allowed = match guest_rule(req.method(), path) {
            None => false,
            Some(GuestRule::Any | GuestRule::RoomFiles) => true,
            Some(GuestRule::OwnRoom) => params.is_ok_and(|p| {
                p.iter()
                    .find(|(k, _)| *k == "id")
                    .is_some_and(|(_, v)| v == room)
            }),
        };
        if !allowed {
            return refused();
        }
    }
    req.extensions_mut().insert(auth);
    next.run(req).await
}
