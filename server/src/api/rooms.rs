//! `/rooms` (PROTOCOL §2.4). The WebSocket endpoint lives in `room::ws`.

use std::collections::{HashMap, HashSet};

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
use crate::entitlements::{self, RoomTerms};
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
    /// Seats, the owner included; `null` = unlimited (HOSTED §5.2).
    capacity: Option<i64>,
    demo: bool,
    /// The owner's plan ended: nobody but admins can enter (HOSTED §4.3).
    suspended: bool,
    /// Calls are available in this room (HOSTED §5.3).
    calls: bool,
    /// `"/g/{token}"` for the owner and admins when the public link is on (part 2b).
    guest_link: Option<String>,
}

/// Room ids are 10-character slugs.
const ROOM_ID_LEN: usize = 10;

fn room_info(state: &AppState, row: &RoomRow, terms: RoomTerms) -> RoomInfo {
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
        settings: effective_settings(state, row.settings()),
        created_at: row.created_at,
        last_active_at: row.last_active_at,
        online,
        now_playing,
        capacity: terms.capacity,
        demo: row.demo,
        suspended: terms.suspended,
        calls: terms.calls,
        guest_link: None,
    }
}

/// `listed` does nothing in hosted mode and reads as off (HOSTED §5.3).
fn effective_settings(state: &AppState, mut s: RoomSettings) -> RoomSettings {
    if state.config.mode.is_hosted() {
        s.listed = false;
    }
    s
}

/// `RoomInfo` of one room, with its owner's current terms.
async fn info_of(state: &AppState, row: &RoomRow) -> ApiResult<RoomInfo> {
    let terms = entitlements::room_terms(state, row).await?;
    Ok(room_info(state, row, terms))
}

/// Checks a settings patch against the server's rules; hosted mode drops `listed`.
fn check_patch(state: &AppState, patch: &mut RoomSettingsPatch) -> ApiResult<()> {
    // Public links arrive in part 2b of the hosted edition; nothing can switch them on yet.
    if patch.guest_access == Some(true) {
        return Err(ApiError::forbidden(
            "Public links are not available on this server yet.",
        ));
    }
    if state.config.mode.is_hosted() {
        patch.listed = None;
    }
    Ok(())
}

async fn list(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let uid = &auth.user.id;
    let hosted = state.config.mode.is_hosted();
    let listed = async {
        if hosted {
            Ok(Vec::new())
        } else {
            db::rooms::list_listed(&state.db, uid).await
        }
    };
    let (mine, listed, recent) = tokio::try_join!(
        db::rooms::list_owned(&state.db, uid),
        listed,
        db::rooms::list_recent(&state.db, uid, hosted),
    )?;
    let all: Vec<RoomRow> = mine.iter().chain(&listed).chain(&recent).cloned().collect();
    let terms: HashMap<String, RoomTerms> = entitlements::room_terms_many(&state, &all).await?;
    // The queries are disjoint by construction; dedupe anyway so no room appears twice.
    let mut seen = HashSet::new();
    let mut section = |rows: Vec<RoomRow>| -> Vec<RoomInfo> {
        rows.iter()
            .filter(|r| seen.insert(r.id.clone()))
            .map(|r| {
                let t = terms.get(&r.id).copied().unwrap_or(RoomTerms::UNLIMITED);
                room_info(&state, r, t)
            })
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
    if !auth.caps().create_rooms {
        return Err(ApiError::forbidden("You are not allowed to create rooms."));
    }
    let name = validate_room_name(&req.name).map_err(ApiError::bad_request)?;
    let mut patch = req.settings.unwrap_or_default();
    check_patch(&state, &mut patch)?;
    // The plan's room count (HOSTED §5.3); demo rooms do not count.
    if let Some(max) = auth.entitlement.max_rooms()
        && entitlements::rooms_owned(&state.db, &auth.user.id).await? >= max
    {
        return Err(ApiError::limit_reached(format!(
            "Your plan allows {max} room{}. Delete one or choose a bigger plan.",
            if max == 1 { "" } else { "s" }
        )));
    }
    let mut settings = RoomSettings::default();
    settings.apply(&patch);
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
        Json(json!({ "room": info_of(&state, &row).await? })),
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
    let info = info_of(&state, &row).await?;
    // Whether the caller would be refused a seat now (HOSTED §5.2). Admins and the owner
    // never are, nor somebody already here in another tab.
    let exempt = auth.user.is_admin() || row.owner_id == auth.user.id;
    let full = match (info.capacity, exempt) {
        (Some(cap), false) => match state.rooms.seats(&id, &auth.user.id) {
            Some((seated, present)) => !present && seated as i64 >= cap,
            None => cap <= 0,
        },
        _ => false,
    };
    Ok(Json(
        json!({ "room": info, "banned": banned, "full": full }),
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
    let mut patch = req.settings;
    if let Some(p) = &mut patch {
        // Switching the public link off is always fine; on, not yet.
        if p.guest_access == Some(true) && row.guest_access {
            p.guest_access = None;
        }
        check_patch(&state, p)?;
    }
    let mut settings = effective_settings(&state, row.settings());
    if let Some(p) = &patch {
        settings.apply(p);
    }
    db::rooms::update(&state.db, &id, &row.name, &row.owner_id, &settings).await?;
    state.rooms.room_updated(&id, name, patch).await;
    let row = load(&state, &id).await?;
    Ok(Json(json!({ "room": info_of(&state, &row).await? })))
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
