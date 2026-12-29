//! `GET /events`: Server-Sent Events (PROTOCOL §2.9).
//!
//! A stream outlives the request that authenticated it, so at every keep-alive interval the
//! session is checked again: the stream ends once the session is gone or the account is
//! disabled, and a role change takes effect for admin-only events.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::HeaderValue;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::{Stream, StreamExt, stream};
use sqlx::SqlitePool;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::time::{Instant, Interval, MissedTickBehavior};

use crate::auth::AuthUser;
use crate::db;
use crate::events;
use crate::state::AppState;
use crate::util;

const KEEP_ALIVE: Duration = Duration::from_secs(20);

pub fn router() -> Router<AppState> {
    Router::new().route("/events", get(events))
}

async fn events(State(state): State<AppState>, auth: AuthUser) -> Response {
    let rx = state.events.subscribe();
    let events = event_stream(state.db.clone(), rx, &auth, KEEP_ALIVE)
        .map(|ev| Ok::<_, Infallible>(Event::default().event(ev.name).data(&*ev.data)))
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

/// `Some(is_admin)` while `session` is live and its account enabled, `None` otherwise.
pub async fn recheck(db: &SqlitePool, session: &[u8; 32], now: i64) -> sqlx::Result<Option<bool>> {
    Ok(db::sessions::lookup(db, session, now)
        .await?
        .filter(|s| !s.user.disabled)
        .map(|s| s.user.is_admin()))
}

struct Subscriber {
    rx: broadcast::Receiver<Arc<events::Event>>,
    recheck: Interval,
    is_admin: bool,
}

/// The events `auth` may see, re-validating the session every `every`.
fn event_stream(
    db: SqlitePool,
    rx: broadcast::Receiver<Arc<events::Event>>,
    auth: &AuthUser,
    every: Duration,
) -> impl Stream<Item = Arc<events::Event>> + use<> {
    let mut recheck_tick = tokio::time::interval_at(Instant::now() + every, every);
    recheck_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let sub = Subscriber {
        rx,
        recheck: recheck_tick,
        is_admin: auth.user.is_admin(),
    };
    let user_id: Arc<str> = auth.user.id.as_str().into();
    let session = auth.session;
    stream::unfold(sub, move |mut sub| {
        let (db, user_id) = (db.clone(), user_id.clone());
        async move {
            loop {
                tokio::select! {
                    r = sub.rx.recv() => match r {
                        Ok(ev) if ev.visible_to(&user_id, sub.is_admin) => return Some((ev, sub)),
                        Ok(_) => {}
                        // Too slow: skip ahead rather than hold anyone up.
                        Err(RecvError::Lagged(n)) => {
                            tracing::debug!(skipped = n, "SSE subscriber lagged");
                        }
                        Err(RecvError::Closed) => return None,
                    },
                    _ = sub.recheck.tick() => match recheck(&db, &session, util::now_ms()).await {
                        Ok(Some(is_admin)) => sub.is_admin = is_admin,
                        Ok(None) => return None,
                        // A transient database problem does not end the stream.
                        Err(e) => tracing::warn!(error = %e, "SSE session check failed"),
                    },
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::users::{AdminPatch, Caps, NewUser};
    use crate::events::EventBus;
    use serde_json::json;

    #[tokio::test]
    async fn streams_follow_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let db = db::connect(&dir.path().join("t.db")).await.unwrap();
        let new = NewUser {
            username: "sam",
            display_name: "Sam",
            password_hash: "x",
            role: "user",
            caps: Caps {
                create_rooms: true,
                upload: false,
                download: false,
                manage_library: false,
            },
            avatar_color: "#ffffff",
            email: None,
        };
        let user = db::users::insert(&db, "u1", &new, 1).await.unwrap();
        let session = [7u8; 32];
        let far = util::now_ms() + 3_600_000;
        db::sessions::insert(&db, &session, "u1", 1, far, None)
            .await
            .unwrap();
        let auth = AuthUser {
            user,
            session,
            entitlement: crate::entitlements::Entitlement::unlimited(),
        };
        let now = util::now_ms();
        assert_eq!(recheck(&db, &session, now).await.unwrap(), Some(false));
        assert_eq!(recheck(&db, &[0u8; 32], now).await.unwrap(), None);

        let bus = EventBus::default();
        let every = Duration::from_millis(50);
        let wait = Duration::from_secs(2);
        // Polled continuously, as the SSE response does; `None` marks the end.
        let drive = |rx| {
            let stream = event_stream(db.clone(), rx, &auth, every);
            let (tx, out) = tokio::sync::mpsc::unbounded_channel();
            tokio::spawn(async move {
                let mut stream = Box::pin(stream);
                while let Some(ev) = stream.next().await {
                    let _ = tx.send(Some(ev.data.to_string()));
                }
                let _ = tx.send(None);
            });
            out
        };
        let patch = |p: AdminPatch<'static>| {
            let db = db.clone();
            async move { db::users::update_admin(&db, "u1", &p).await.unwrap() }
        };
        let mut out = drive(bus.subscribe());

        // Someone else's download is admin-only: skipped. After a promotion it is shown.
        bus.download(&json!({ "id": "d1" }), Some("other".into()));
        tokio::time::sleep(every * 2).await;
        patch(AdminPatch {
            role: Some("admin"),
            ..Default::default()
        })
        .await;
        tokio::time::sleep(every * 4).await;
        bus.download(&json!({ "id": "d2" }), Some("other".into()));
        let ev = tokio::time::timeout(wait, out.recv()).await.unwrap();
        assert_eq!(ev, Some(Some(r#"{"id":"d2"}"#.to_owned())));

        // Disabling the account ends the stream at the next check.
        patch(AdminPatch {
            disabled: Some(true),
            ..Default::default()
        })
        .await;
        let end = tokio::time::timeout(wait, out.recv()).await.unwrap();
        assert_eq!(end, Some(None));

        // So does a revoked session.
        patch(AdminPatch {
            disabled: Some(false),
            ..Default::default()
        })
        .await;
        let mut out = drive(bus.subscribe());
        db::sessions::delete(&db, &session).await.unwrap();
        let end = tokio::time::timeout(wait, out.recv()).await.unwrap();
        assert_eq!(end, Some(None));
    }
}
