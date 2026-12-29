//! `/rooms` (PROTOCOL §2.4). The WebSocket endpoint lives in `room::ws`.

use std::collections::{HashMap, HashSet};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Body;
use crate::auth::AuthUser;
use crate::db;
use crate::db::rooms::{NewRoomOpts, RoomRow};
use crate::db::users::UserRow;
use crate::entitlements::{self, RoomTerms};
use crate::error::{ApiError, ApiResult};
use crate::guests;
use crate::room::protocol::{KickReason, RoomSettings, RoomSettingsPatch, UserRef};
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
        .route("/rooms/{id}/guest-link/reset", post(reset_guest_link))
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
    /// Seats, the owner included; `null` = unlimited (PRODUCTION §5.2).
    capacity: Option<i64>,
    demo: bool,
    /// The owner's plan ended: nobody but admins can enter (PRODUCTION §4.3).
    suspended: bool,
    /// Calls are available in this room (PRODUCTION §5.3).
    calls: bool,
    /// `"/g/{token}"` for the owner and admins while the public link is on and allowed.
    guest_link: Option<String>,
}

/// Room ids are 10-character slugs.
const ROOM_ID_LEN: usize = 10;

/// `RoomInfo` of `row` as `reader` sees it.
fn room_info(state: &AppState, row: &RoomRow, terms: RoomTerms, reader: &UserRow) -> RoomInfo {
    let (online, mut now_playing) = state.rooms.live_info(&row.id).unwrap_or_else(|| {
        let np = row
            .playback_snapshot()
            .and_then(|p| p.media)
            .map(|m| NowPlaying::from(&m));
        (0, np)
    });
    let privileged = reader.is_admin() || reader.id == row.owner_id;
    // A library file's thumbnail only for those who could load it (PRODUCTION §5.4): admins,
    // in private mode any account, and the owner of a room that is not a demo (whose files
    // are their own). No query per room: who may read is decided by roles alone.
    let thumbnail_ok = reader.is_admin()
        || (!state.config.mode.is_production() && !reader.is_guest())
        || (reader.id == row.owner_id && !row.demo);
    if let Some(np) = now_playing
        .as_mut()
        .filter(|np| np.library && !thumbnail_ok)
    {
        np.thumbnail = None;
    }
    let guest_link = row
        .guest_token
        .as_deref()
        .filter(|_| privileged && row.guest_access && terms.public_links)
        .map(guests::link);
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
        guest_link,
    }
}

/// `listed` does nothing in production mode and reads as off (PRODUCTION §5.3).
fn effective_settings(state: &AppState, mut s: RoomSettings) -> RoomSettings {
    if state.config.mode.is_production() {
        s.listed = false;
    }
    s
}

/// `RoomInfo` of one room, with its owner's current terms.
async fn info_of(state: &AppState, row: &RoomRow, reader: &UserRow) -> ApiResult<RoomInfo> {
    let terms = entitlements::room_terms(state, row).await?;
    Ok(room_info(state, row, terms, reader))
}

/// Checks a settings patch against the server's rules; production mode drops `listed`.
/// Switching the public link on is checked by the caller (`guests::check_allowed`).
fn check_patch(state: &AppState, patch: &mut RoomSettingsPatch) {
    if state.config.mode.is_production() {
        patch.listed = None;
    }
}

async fn list(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let uid = &auth.user.id;
    let production = state.config.mode.is_production();
    let listed = async {
        if production {
            Ok(Vec::new())
        } else {
            db::rooms::list_listed(&state.db, uid).await
        }
    };
    let (mine, listed, recent) = tokio::try_join!(
        db::rooms::list_owned(&state.db, uid),
        listed,
        db::rooms::list_recent(&state.db, uid, production),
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
                room_info(&state, r, t, &auth.user)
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
        return Err(auth.entitlement.refusal(
            "Creating rooms needs an active plan.",
            "You are not allowed to create rooms.",
        ));
    }
    let name = validate_room_name(&req.name).map_err(ApiError::bad_request)?;
    let mut patch = req.settings.unwrap_or_default();
    check_patch(&state, &mut patch);
    let mut settings = RoomSettings::default();
    settings.apply(&patch);
    let id = util::random_id(ROOM_ID_LEN);
    if settings.guest_access {
        guests::check_allowed_for(&state, &auth.user.id, false).await?;
    }
    // The plan's room count (PRODUCTION §5.3), checked in the insert itself; demo rooms do not
    // count.
    let opts = NewRoomOpts {
        max_rooms: auth.entitlement.max_rooms(),
        ..Default::default()
    };
    let now = util::now_ms();
    if !db::rooms::insert(&state.db, &id, &name, &auth.user.id, &settings, now, opts).await? {
        let max = opts.max_rooms.unwrap_or(0);
        return Err(ApiError::limit_reached(format!(
            "Your plan allows {max} room{}. Delete one or choose a bigger plan.",
            if max == 1 { "" } else { "s" }
        )));
    }
    if settings.guest_access {
        db::rooms::ensure_guest_token(&state.db, &id, &guests::new_token()).await?;
    }
    let row = db::rooms::get(&state.db, &id)
        .await?
        .ok_or_else(ApiError::internal)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "room": info_of(&state, &row, &auth.user).await? })),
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
    let banned = match state.rooms.is_banned(&id, &auth.user.id) {
        Some(b) => b,
        None => db::rooms::membership(&state.db, &id, &auth.user.id)
            .await?
            .unwrap_or(false),
    };
    let info = info_of(&state, &row, &auth.user).await?;
    // Whether the caller would be refused a seat now (PRODUCTION §5.2). Admins and the owner
    // never are, nor somebody already here in another tab.
    let exempt = auth.user.is_admin() || row.owner_id == auth.user.id;
    let full = !exempt && would_be_full(&state, &id, &auth.user.id, info.capacity);
    Ok(Json(
        json!({ "room": info, "banned": banned, "full": full }),
    ))
}

/// Whether `user_id` would be refused a seat in the room now (PRODUCTION §5.2); somebody
/// already connected keeps theirs.
pub(super) fn would_be_full(
    state: &AppState,
    room_id: &str,
    user_id: &str,
    capacity: Option<i64>,
) -> bool {
    let Some(cap) = capacity else {
        return false;
    };
    match state.rooms.seats(room_id, user_id) {
        Some((seated, present)) => !present && seated as i64 >= cap,
        None => cap <= 0,
    }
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
        if row.demo && *n != row.name {
            return Err(ApiError::forbidden("The demo room cannot be renamed."));
        }
        row.name = n.clone();
    }
    let mut patch = req.settings;
    let mut switched_off = false;
    if let Some(p) = &mut patch {
        match p.guest_access {
            Some(on) if on == row.guest_access => p.guest_access = None,
            Some(true) => guests::check_allowed(&state, &row).await?,
            Some(false) => switched_off = true,
            None => {}
        }
        check_patch(&state, p);
    }
    let mut settings = effective_settings(&state, row.settings());
    if let Some(p) = &patch {
        settings.apply(p);
    }
    if settings.guest_access {
        db::rooms::ensure_guest_token(&state.db, &id, &guests::new_token()).await?;
    }
    db::rooms::update(&state.db, &id, &row.name, &row.owner_id, &settings).await?;
    state.rooms.room_updated(&id, name, patch).await;
    if switched_off {
        guests::remove_all(&state, &id, KickReason::GuestAccessOff).await?;
    }
    let row = load(&state, &id).await?;
    Ok(Json(
        json!({ "room": info_of(&state, &row, &auth.user).await? }),
    ))
}

/// `POST /rooms/:id/guest-link/reset`: a new token; the old link stops working and the
/// room's guests are removed (`kicked {reason:"guest_access_off"}`).
async fn reset_guest_link(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = load(&state, &id).await?;
    require_owner(&auth, &row)?;
    if row.demo {
        return Err(ApiError::forbidden(
            "The demo room cannot have a public link.",
        ));
    }
    db::rooms::set_guest_token(&state.db, &id, &guests::new_token()).await?;
    guests::remove_all(&state, &id, KickReason::GuestAccessOff).await?;
    let row = load(&state, &id).await?;
    Ok(Json(
        json!({ "room": info_of(&state, &row, &auth.user).await? }),
    ))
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
