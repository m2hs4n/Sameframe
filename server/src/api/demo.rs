//! `POST /demo` (PRODUCTION §6, §10.3), production mode: the caller's demo room.

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};

use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::state::AppState;

pub fn production_router() -> Router<AppState> {
    Router::new().route("/demo", post(open))
}

async fn open(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let room = crate::demo::open(&state, &auth.user).await?;
    Ok(Json(json!({ "roomId": room })))
}
