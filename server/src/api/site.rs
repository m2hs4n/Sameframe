//! `/site`, `/site/legal/{doc}` (public) and `/admin/site` (PRODUCTION §8, §10.2, §10.4).
//! Both modes.

use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Map, Value, json};

use super::Body;
use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::site::{self, SiteInfo};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/site", get(show))
        .route("/site/legal/{doc}", get(legal))
        .route("/admin/site", get(admin_show).patch(admin_update))
}

async fn show(State(state): State<AppState>) -> ApiResult<Json<SiteInfo>> {
    Ok(Json(site::info(&state).await?))
}

async fn legal(State(state): State<AppState>, Path(doc): Path<String>) -> ApiResult<Json<Value>> {
    let s = site::load(&state.db).await?;
    let text = match doc.as_str() {
        "terms" => s.terms,
        "privacy" => s.privacy,
        _ => String::new(),
    };
    if text.is_empty() {
        return Err(ApiError::not_found("There is no such page."));
    }
    Ok(Json(json!({ "text": text })))
}

async fn admin_show(State(state): State<AppState>, _: AdminUser) -> ApiResult<Json<Value>> {
    let s = site::load(&state.db).await?;
    Ok(Json(json!({ "settings": s })))
}

async fn admin_update(
    State(state): State<AppState>,
    _: AdminUser,
    Body(patch): Body<Map<String, Value>>,
) -> ApiResult<Json<Value>> {
    let before = site::load(&state.db).await?;
    let mut s = before.clone();
    site::apply_patch(&mut s, patch)?;
    // Only a medium that changes is checked: an unrelated edit is never refused because
    // the stored one went stale (part 2 handles a vanished demo file at play time).
    if s.demo.media != before.demo.media
        && let Some(m) = s.demo.media.take()
    {
        s.demo.media = Some(site::check_demo_media(&state.db, m).await?);
    }
    site::save(&state.db, &s).await?;
    // Demo rooms go when the demo is switched off or its medium changes (PRODUCTION §6).
    if !s.demo_available() || s.demo.media != before.demo.media {
        crate::demo::delete_all(&state).await?;
    }
    Ok(Json(json!({ "settings": s })))
}
