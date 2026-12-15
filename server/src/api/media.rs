//! `POST /media/resolve` (PROTOCOL §2.5).

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Body;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::media::resolve;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/media/resolve", post(resolve_url))
}

#[derive(Deserialize)]
struct ResolveReq {
    url: String,
}

async fn resolve_url(
    State(state): State<AppState>,
    _: AuthUser,
    Body(req): Body<ResolveReq>,
) -> ApiResult<Json<Value>> {
    let c = resolve::resolve(&state.http, &req.url)
        .await
        .map_err(|e| ApiError::bad_request(e.0))?;
    Ok(Json(
        json!({ "media": c.media, "embeddable": c.embeddable }),
    ))
}
