//! `GET /events`: Server-Sent Events (PROTOCOL §2.9).

use std::convert::Infallible;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::HeaderValue;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::{StreamExt, stream};
use tokio::sync::broadcast::error::RecvError;

use crate::auth::AuthUser;
use crate::state::AppState;

const KEEP_ALIVE: Duration = Duration::from_secs(20);

pub fn router() -> Router<AppState> {
    Router::new().route("/events", get(events))
}

async fn events(State(state): State<AppState>, auth: AuthUser) -> Response {
    let rx = state.events.subscribe();
    let is_admin = auth.user.is_admin();
    let user_id = auth.user.id;
    let events = stream::unfold(rx, move |mut rx| {
        let user_id = user_id.clone();
        async move {
            loop {
                match rx.recv().await {
                    Ok(ev) if ev.visible_to(&user_id, is_admin) => {
                        let sse = Event::default().event(ev.name).data(&*ev.data);
                        return Some((Ok::<_, Infallible>(sse), rx));
                    }
                    Ok(_) => {}
                    // Too slow: skip ahead rather than hold anyone up.
                    Err(RecvError::Lagged(n)) => {
                        tracing::debug!(skipped = n, "SSE subscriber lagged");
                    }
                    Err(RecvError::Closed) => return None,
                }
            }
        }
    })
    // End the stream on shutdown so graceful shutdown is not held open.
    .take_until(state.shutdown.clone().cancelled_owned());

    let mut res = Sse::new(events)
        .keep_alive(KeepAlive::new().interval(KEEP_ALIVE).text("keep-alive"))
        .into_response();
    let h = res.headers_mut();
    h.insert("cache-control", HeaderValue::from_static("no-cache"));
    // Tell nginx-style proxies not to buffer the stream.
    h.insert("x-accel-buffering", HeaderValue::from_static("no"));
    res
}
