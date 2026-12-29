//! Demo rooms (PRODUCTION §6), production mode.
//!
//! A demo room is a normal room with `rooms.demo = 1`, owned by the visitor, created with
//! the operator's demo medium loaded and paused at 0. The room state locks it
//! (`RoomPolicy::demo`); its terms come from the site settings (`RoomTerms::of`).

use crate::db;
use crate::db::Scope;
use crate::db::rooms::NewRoomOpts;
use crate::db::users::UserRow;
use crate::error::{ApiError, ApiResult};
use crate::media::{library_lookup, resolve};
use crate::room::protocol::{Media, MediaSource, Playback, RoomSettings};
use crate::site::DemoMedia;
use crate::state::AppState;
use crate::util;

/// A demo room lives this long.
pub const LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;
pub const ROOM_NAME: &str = "Demo room";
const ROOM_ID_LEN: usize = 10;

fn unavailable() -> ApiError {
    ApiError::not_found("There is no demo on this server right now.")
}

/// The caller's demo room, created when needed (one per user). `404` when no demo is set
/// or enabled, or its medium cannot be played any more.
pub async fn open(state: &AppState, user: &UserRow) -> ApiResult<String> {
    let site = crate::site::load(&state.db).await?;
    let Some(medium) = site.demo.media.clone().filter(|_| site.demo_available()) else {
        return Err(unavailable());
    };
    let now = util::now_ms();
    if let Some(room) = db::rooms::demo_of(&state.db, &user.id).await? {
        if room.created_at > now - LIFETIME_MS {
            return Ok(room.id);
        }
        // Past its lifetime and not cleaned up yet: a fresh one replaces it.
        delete(state, &room.id).await?;
    }
    let media = build_media(state, medium, user, now).await?;
    let playback = Playback {
        media: Some(media),
        ..Playback::idle(now)
    };
    let playback = serde_json::to_string(&playback).expect("playback serializes");
    let id = util::random_id(ROOM_ID_LEN);
    let opts = NewRoomOpts {
        demo: true,
        playback: Some(&playback),
        ..Default::default()
    };
    let settings = RoomSettings::default();
    if db::rooms::insert(&state.db, &id, ROOM_NAME, &user.id, &settings, now, opts).await? {
        return Ok(id);
    }
    // A concurrent request created it first.
    db::rooms::demo_of(&state.db, &user.id)
        .await?
        .map(|r| r.id)
        .ok_or_else(ApiError::internal)
}

/// The demo medium as a room entry. A library file is looked up without the "only your own
/// files" rule: the demo, not the visitor, adds it.
async fn build_media(
    state: &AppState,
    medium: DemoMedia,
    user: &UserRow,
    now: i64,
) -> ApiResult<Media> {
    let added_by = user.to_ref();
    let id = util::new_id();
    match medium {
        DemoMedia::Url { url } => {
            let c = resolve::resolve(&state.http, &url)
                .await
                .map_err(|_| unavailable())?;
            let m = c.media;
            Ok(Media {
                id,
                source: m.source,
                kind: m.kind,
                url: m.url,
                ref_: m.ref_,
                title: m.title,
                thumbnail: m.thumbnail,
                duration: m.duration,
                added_by,
                added_at: now,
                subtitles: Vec::new(),
            })
        }
        DemoMedia::File { file_id } => {
            let file = library_lookup::ready_file(&state.db, &file_id, Scope::ALL)
                .await?
                .ok_or_else(unavailable)?;
            Ok(Media {
                id,
                source: MediaSource::File,
                kind: file.kind,
                url: format!("/api/files/{}/stream", file.id),
                ref_: Some(file.id),
                title: file.title,
                thumbnail: file.thumbnail,
                duration: file.duration,
                added_by,
                added_at: now,
                subtitles: file.subtitles,
            })
        }
    }
}

/// Deletes one demo room (its guests cannot exist; its people are kicked).
async fn delete(state: &AppState, room_id: &str) -> ApiResult<()> {
    db::rooms::delete(&state.db, room_id).await?;
    state.rooms.room_deleted(room_id).await;
    Ok(())
}

/// Deletes demo rooms created at or before `before`; returns how many. Connected people
/// receive `kicked {reason:"room_deleted"}`.
pub async fn delete_created_before(state: &AppState, before: i64) -> sqlx::Result<usize> {
    let ids = db::rooms::delete_demos(&state.db, before).await?;
    for id in &ids {
        state.rooms.room_deleted(id).await;
    }
    Ok(ids.len())
}

/// The demo was switched off or its medium changed: every demo room goes.
pub async fn delete_all(state: &AppState) -> sqlx::Result<usize> {
    delete_created_before(state, i64::MAX).await
}
