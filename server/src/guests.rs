//! Guests and public room links (PRODUCTION §3.3), both modes.
//!
//! A guest is a `users` row with `guest_room_id` set; it goes with its room (`ON DELETE
//! CASCADE`), and its sessions and membership go with it. What a guest session may call is
//! decided in one place, `auth::guard`.
//!
//! Chat history is in memory only and keeps a `UserRef` copy, as do the media and queue
//! entries a guest added (`queue_items.added_by` is `ON DELETE SET NULL`); deleting a guest
//! therefore leaves history intact.

use axum::http::HeaderMap;
use axum::http::header::SET_COOKIE;

use crate::auth::session;
use crate::db;
use crate::db::rooms::RoomRow;
use crate::db::users::UserRow;
use crate::entitlements;
use crate::error::{ApiError, ApiResult};
use crate::room::protocol::KickReason;
use crate::state::AppState;
use crate::util;

/// Length of a public-link token (URL-safe characters).
pub const TOKEN_LEN: usize = 22;

pub fn new_token() -> String {
    util::random_id(TOKEN_LEN)
}

/// `"/g/{token}"`.
pub fn link(token: &str) -> String {
    format!("/g/{token}")
}

/// Whether `room` may have a public link now: never a demo room; production — the owner's
/// plan has `publicLinks` (admins always); private — the site setting `guestLinks`.
/// The error is what `PATCH /rooms/:id` answers: `402 plan_required` when a plan without
/// public links is the reason, else `403 forbidden`.
pub async fn check_allowed(state: &AppState, room: &RoomRow) -> ApiResult<()> {
    check_allowed_for(state, &room.owner_id, room.demo).await
}

/// [`check_allowed`] for a room owned by `owner_id` (also one about to be created).
pub async fn check_allowed_for(state: &AppState, owner_id: &str, demo: bool) -> ApiResult<()> {
    if demo {
        return Err(ApiError::forbidden(
            "The demo room cannot have a public link.",
        ));
    }
    let mode = state.config.mode;
    if mode.is_production() {
        let owner = entitlements::of_user_id(&state.db, mode, owner_id).await?;
        let ok = owner.is_some_and(|(_, e)| e.in_good_standing() && e.public_links_allowed());
        if !ok {
            return Err(ApiError::plan_required(
                "Public links are not included in the room owner's plan.",
            ));
        }
    } else if !crate::site::load(&state.db).await?.guest_links {
        return Err(ApiError::forbidden(
            "Public room links are not enabled on this server.",
        ));
    }
    Ok(())
}

/// Removes every guest of a room: deleted from the database, their sockets closed with
/// `reason`.
pub async fn remove_all(state: &AppState, room_id: &str, reason: KickReason) -> ApiResult<()> {
    let ids = db::users::delete_guests_of_room(&state.db, room_id).await?;
    state.rooms.remove_users(room_id, ids, reason).await;
    Ok(())
}

/// Removes one guest (their session ended).
pub async fn remove(state: &AppState, guest: &UserRow, reason: KickReason) -> ApiResult<()> {
    let Some(room) = guest.guest_room_id.as_deref() else {
        return Ok(());
    };
    db::users::delete_guest(&state.db, &guest.id).await?;
    state
        .rooms
        .remove_users(room, vec![guest.id.clone()], reason)
        .await;
    Ok(())
}

/// Hourly (both modes): guests without a live session are removed.
pub async fn cleanup(state: &AppState, now: i64) -> sqlx::Result<usize> {
    let stale = db::users::stale_guests(&state.db, now).await?;
    for (id, room) in &stale {
        db::users::delete_guest(&state.db, id).await?;
        state
            .rooms
            .remove_users(room, vec![id.clone()], KickReason::SignedOut)
            .await;
    }
    Ok(stale.len())
}

/// Creates a guest of `room_id` and their 24-hour session in one transaction; returns the
/// guest and the headers that set the cookie.
pub async fn create(
    state: &AppState,
    room_id: &str,
    display_name: &str,
    user_agent: Option<&str>,
) -> ApiResult<(UserRow, HeaderMap)> {
    let now = util::now_ms();
    let token = session::new_token();
    let ua = user_agent.map(|u| u.chars().take(300).collect::<String>());
    let mut tx = state.db.begin().await?;
    let color = db::users::pick_avatar_color();
    let user = db::users::insert_guest(
        &mut *tx,
        &util::new_id(),
        room_id,
        display_name,
        &color,
        now,
    )
    .await?;
    db::sessions::insert(
        &mut *tx,
        &session::hash_token(&token),
        &user.id,
        now,
        now + session::GUEST_LIFETIME_MS,
        ua.as_deref(),
    )
    .await?;
    tx.commit().await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        SET_COOKIE,
        session::cookie_for(state, &token, session::GUEST_LIFETIME_MS),
    );
    Ok((user, headers))
}
