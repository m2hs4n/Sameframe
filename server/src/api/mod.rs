//! REST API under `/api`. Each module contributes a router; `router()` merges them.

pub mod admin;
pub mod auth;
pub mod downloads;
pub mod events;
pub mod library;
pub mod media;
pub mod rooms;
pub mod stream;
pub mod uploads;

use axum::extract::FromRequest;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::state::AppState;

/// JSON request body whose rejections use the API error shape.
#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(ApiError))]
pub struct Body<T>(pub T);

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .merge(auth::router())
        .merge(admin::router())
        .merge(rooms::router())
        .merge(media::router())
        .merge(library::router())
        .merge(stream::router())
        .merge(uploads::router())
        .merge(downloads::router())
        .merge(events::router())
        .fallback(not_found)
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") }))
}

pub async fn not_found() -> ApiError {
    ApiError::not_found("No such API endpoint.")
}
