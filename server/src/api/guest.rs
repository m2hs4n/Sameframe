//! `GET/POST /guest/{token}`: the public room link (PRODUCTION §3.3, §10.2), both modes.

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::header::USER_AGENT;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Body;
use super::rooms::would_be_full;
use crate::auth::{AuthUser, validate_display_name};
use crate::db;
use crate::db::rooms::RoomRow;
use crate::entitlements::{self, RoomTerms};
use crate::error::{ApiError, ApiResult};
use crate::guests;
use crate::room::protocol::KickReason;
use crate::security::ClientIp;
use crate::state::AppState;
use crate::util;

const SMALL_BODY: usize = 8 * 1024;

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/guest/{token}",
        get(show)
            .post(join)
            .layer(DefaultBodyLimit::max(SMALL_BODY)),
    )
}

fn dead_link() -> ApiError {
    ApiError::not_found("This link does not work any more. Ask for a new one.")
}

/// The room behind a working link: it exists, its public link is on and still allowed
/// (a plan that lost `publicLinks`, or the private site setting switched off, ends it).
/// A suspended room answers `402 plan_required`.
async fn linked_room(state: &AppState, token: &str) -> ApiResult<(RoomRow, RoomTerms)> {
    let room = db::rooms::by_guest_token(&state.db, token)
        .await?
        .filter(|r| r.guest_access)
        .ok_or_else(dead_link)?;
    // Suspended first: an owner without a plan has no public links either, and the page
    // should say the room is paused rather than that the link is dead.
    let terms = entitlements::room_terms(state, &room).await?;
    if terms.suspended {
        return Err(ApiError::plan_required(
            "This room is paused until its owner renews their plan.",
        ));
    }
    guests::check_allowed(state, &room)
        .await
        .map_err(|_| dead_link())?;
    Ok((room, terms))
}

async fn show(State(state): State<AppState>, Path(token): Path<String>) -> ApiResult<Json<Value>> {
    let (room, terms) = linked_room(&state, &token).await?;
    let online = state.rooms.live_info(&room.id).map_or(0, |(n, _)| n);
    let full = would_be_full(&state, &room.id, "", terms.capacity);
    Ok(Json(json!({
        "room": {
            "id": room.id,
            "name": room.name,
            "owner": room.owner_ref(),
            "online": online,
            "capacity": terms.capacity,
        },
        "full": full,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JoinReq {
    display_name: String,
}

/// Creates a guest and signs them in. A signed-in account gets itself back; the same
/// room's guest gets itself back; another room's guest is replaced.
async fn join(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Path(token): Path<String>,
    Body(req): Body<JoinReq>,
) -> ApiResult<Response> {
    let (room, terms) = linked_room(&state, &token).await?;
    if let Some(auth) = AuthUser::resolve(&headers, &state).await? {
        match auth.user.guest_room_id.as_deref() {
            Some(r) if r != room.id => {
                guests::remove(&state, &auth.user, KickReason::SignedOut).await?;
            }
            _ => {
                let body = json!({ "user": auth.to_api(), "roomId": room.id });
                return Ok((StatusCode::OK, Json(body)).into_response());
            }
        }
    }
    let name = validate_display_name(&req.display_name)?;
    if !state.guest_limiter.hit_ip(&ip, util::now_ms()) {
        return Err(ApiError::rate_limited(
            "Too many people joined from your network. Try again in a few minutes.",
        ));
    }
    if room.locked {
        return Err(ApiError::forbidden(
            "This room is locked: nobody new can join.",
        ));
    }
    if would_be_full(&state, &room.id, "", terms.capacity) {
        let cap = terms.capacity.unwrap_or(0);
        return Err(ApiError::room_full(format!(
            "This room is full ({cap} of {cap})."
        )));
    }
    let ua = headers.get(USER_AGENT).and_then(|v| v.to_str().ok());
    let (user, cookie) = guests::create(&state, &room.id, &name, ua).await?;
    let user = entitlements::own_user_api(&state.db, state.config.mode, &user).await?;
    let body = json!({ "user": user, "roomId": room.id });
    Ok((StatusCode::CREATED, cookie, Json(body)).into_response())
}
