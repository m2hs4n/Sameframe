//! `/rooms` (PROTOCOL §2.4). The WebSocket endpoint lives in `room::ws`.

use std::collections::HashSet;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Body;
use crate::auth::AuthUser;
use crate::db;
use crate::db::rooms::RoomRow;
use crate::error::{ApiError, ApiResult};
use crate::room::protocol::{RoomSettings, RoomSettingsPatch, UserRef};
use crate::room::registry::NowPlaying;
use crate::room::state::validate_room_name;
use crate::room::ws;
use crate::state::AppState;
use crate::util;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/rooms", get(list).post(create))
        .route("/rooms/{id}", get(show).patch(update).delete(remove))
        .route("/rooms/{id}/ws", get(ws::upgrade))
}

/// The `RoomInfo` wire type.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RoomInfo {
    id: String,
    name: String,
    owner_id: String,
    owner: UserRef,
    settings: RoomSettings,
    created_at: i64,
    last_active_at: i64,
    online: usize,
    now_playing: Option<NowPlaying>,
}

/// Room ids are 10-character slugs.
const ROOM_ID_LEN: usize = 10;

fn room_info(state: &AppState, row: &RoomRow) -> RoomInfo {
    let (online, now_playing) = state.rooms.live_info(&row.id).unwrap_or_else(|| {
        let np = row
            .playback_snapshot()
            .and_then(|p| p.media)
            .map(|m| NowPlaying::from(&m));
        (0, np)
    });
    RoomInfo {
        id: row.id.clone(),
        name: row.name.clone(),
        owner_id: row.owner_id.clone(),
        owner: row.owner_ref(),
        settings: row.settings(),
        created_at: row.created_at,
        last_active_at: row.last_active_at,
        online,
        now_playing,
    }
}

async fn list(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let uid = &auth.user.id;
    let (mine, listed, recent) = tokio::try_join!(
        db::rooms::list_owned(&state.db, uid),
        db::rooms::list_listed(&state.db, uid),
        db::rooms::list_recent(&state.db, uid),
    )?;
    // The queries are disjoint by construction; dedupe anyway so no room appears twice.
    let mut seen = HashSet::new();
    let mut section = |rows: Vec<RoomRow>| -> Vec<RoomInfo> {
        rows.iter()
            .filter(|r| seen.insert(r.id.clone()))
            .map(|r| room_info(&state, r))
            .collect()
    };
    let mine = section(mine);
    let listed = section(listed);
    let recent = section(recent);
    Ok(Json(
        json!({ "mine": mine, "listed": listed, "recent": recent }),
    ))
}

#[derive(Deserialize)]
struct CreateRoom {
    name: String,
    settings: Option<RoomSettingsPatch>,
}

async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<CreateRoom>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    if !auth.user.caps().create_rooms {
        return Err(ApiError::forbidden("You are not allowed to create rooms."));
    }
    let name = validate_room_name(&req.name).map_err(ApiError::bad_request)?;
    let mut settings = RoomSettings::default();
    if let Some(p) = &req.settings {
        settings.apply(p);
    }
    let id = util::random_id(ROOM_ID_LEN);
    db::rooms::insert(
        &state.db,
        &id,
        &name,
        &auth.user.id,
        &settings,
        util::now_ms(),
    )
    .await?;
    let row = db::rooms::get(&state.db, &id)
        .await?
        .ok_or_else(ApiError::internal)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "room": room_info(&state, &row) })),
    ))
}

async fn load(state: &AppState, id: &str) -> ApiResult<RoomRow> {
    db::rooms::get(&state.db, id)
        .await?
        .ok_or_else(|| ApiError::not_found("This room does not exist."))
}

async fn show(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = load(&state, &id).await?;
    let banned = db::rooms::membership(&state.db, &id, &auth.user.id)
        .await?
        .unwrap_or(false);
    Ok(Json(
        json!({ "room": room_info(&state, &row), "banned": banned }),
    ))
}

fn require_owner(auth: &AuthUser, row: &RoomRow) -> ApiResult<()> {
    if auth.user.is_admin() || row.owner_id == auth.user.id {
        Ok(())
    } else {
        Err(ApiError::forbidden("Only the room owner can do that."))
    }
}

#[derive(Deserialize)]
struct UpdateRoom {
    name: Option<String>,
    settings: Option<RoomSettingsPatch>,
}

async fn update(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Body(req): Body<UpdateRoom>,
) -> ApiResult<Json<Value>> {
    let mut row = load(&state, &id).await?;
    require_owner(&auth, &row)?;
    let name = match &req.name {
        Some(n) => Some(validate_room_name(n).map_err(ApiError::bad_request)?),
        None => None,
    };
    if let Some(n) = &name {
        row.name = n.clone();
    }
    let mut settings = row.settings();
    if let Some(p) = &req.settings {
        settings.apply(p);
    }
    db::rooms::update(&state.db, &id, &row.name, &row.owner_id, &settings).await?;
    state.rooms.room_updated(&id, name, req.settings).await;
    let row = load(&state, &id).await?;
    Ok(Json(json!({ "room": room_info(&state, &row) })))
}

async fn remove(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let row = load(&state, &id).await?;
    require_owner(&auth, &row)?;
    db::rooms::delete(&state.db, &id).await?;
    state.rooms.room_deleted(&id).await;
    Ok(StatusCode::NO_CONTENT)
}
