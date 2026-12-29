//! `subscriptions` (PRODUCTION §4.2): at most one per user, with a copy of the plan's limits.

use std::collections::HashMap;

use serde::Serialize;
use sqlx::{FromRow, SqliteConnection, SqliteExecutor, SqlitePool};

use super::plans::PlanRow;

/// The `Limits` wire type: what a plan allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub storage_bytes: i64,
    pub max_viewers: i64,
    pub max_rooms: i64,
    pub downloads: bool,
    pub calls: bool,
    pub public_links: bool,
}

impl Limits {
    /// What applies without an active plan in production mode: nothing.
    pub const NONE: Limits = Limits {
        storage_bytes: 0,
        max_viewers: 0,
        max_rooms: 0,
        downloads: false,
        calls: false,
        public_links: false,
    };

    pub fn of_plan(p: &PlanRow) -> Limits {
        Limits {
            storage_bytes: p.storage_bytes(),
            max_viewers: p.max_viewers,
            max_rooms: p.max_rooms,
            downloads: p.downloads,
            calls: p.calls,
            public_links: p.public_links,
        }
    }
}

/// The `Subscription` wire type.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    pub plan_id: Option<String>,
    pub plan_name: String,
    pub limits: Limits,
    pub started_at: i64,
    pub expires_at: Option<i64>,
    pub active: bool,
}

#[derive(Debug, Clone, FromRow)]
pub struct SubscriptionRow {
    pub user_id: String,
    pub plan_id: Option<String>,
    pub plan_name: String,
    pub storage_bytes: i64,
    pub max_viewers: i64,
    pub max_rooms: i64,
    pub downloads: bool,
    pub calls: bool,
    pub public_links: bool,
    pub started_at: i64,
    pub expires_at: Option<i64>,
}

impl SubscriptionRow {
    pub fn is_active(&self, now: i64) -> bool {
        self.expires_at.is_none_or(|e| e > now)
    }

    pub fn limits(&self) -> Limits {
        Limits {
            storage_bytes: self.storage_bytes,
            max_viewers: self.max_viewers,
            max_rooms: self.max_rooms,
            downloads: self.downloads,
            calls: self.calls,
            public_links: self.public_links,
        }
    }

    pub fn to_api(&self, now: i64) -> Subscription {
        Subscription {
            plan_id: self.plan_id.clone(),
            plan_name: self.plan_name.clone(),
            limits: self.limits(),
            started_at: self.started_at,
            expires_at: self.expires_at,
            active: self.is_active(now),
        }
    }
}

pub async fn get(
    db: impl SqliteExecutor<'_>,
    user_id: &str,
) -> sqlx::Result<Option<SubscriptionRow>> {
    sqlx::query_as("SELECT * FROM subscriptions WHERE user_id = ?")
        .bind(user_id)
        .fetch_optional(db)
        .await
}

/// Every subscription by user id (one query for lists of users).
pub async fn all(db: &SqlitePool) -> sqlx::Result<HashMap<String, SubscriptionRow>> {
    let rows: Vec<SubscriptionRow> = sqlx::query_as("SELECT * FROM subscriptions")
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(|r| (r.user_id.clone(), r)).collect())
}

/// Writes the user's subscription: plan `plan` (its limits copied now), started and ending
/// as given.
pub async fn put(
    tx: &mut SqliteConnection,
    user_id: &str,
    plan: &PlanRow,
    started_at: i64,
    expires_at: Option<i64>,
) -> sqlx::Result<()> {
    let l = Limits::of_plan(plan);
    sqlx::query(
        "INSERT INTO subscriptions (user_id, plan_id, plan_name, storage_bytes, max_viewers,
             max_rooms, downloads, calls, public_links, started_at, expires_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (user_id) DO UPDATE SET plan_id = excluded.plan_id,
             plan_name = excluded.plan_name, storage_bytes = excluded.storage_bytes,
             max_viewers = excluded.max_viewers, max_rooms = excluded.max_rooms,
             downloads = excluded.downloads, calls = excluded.calls,
             public_links = excluded.public_links, started_at = excluded.started_at,
             expires_at = excluded.expires_at",
    )
    .bind(user_id)
    .bind(&plan.id)
    .bind(&plan.name)
    .bind(l.storage_bytes)
    .bind(l.max_viewers)
    .bind(l.max_rooms)
    .bind(l.downloads)
    .bind(l.calls)
    .bind(l.public_links)
    .bind(started_at)
    .bind(expires_at)
    .execute(&mut *tx)
    .await
    .map(|_| ())
}

/// Ends an active subscription now (the row stays as the user's last subscription).
pub async fn end(db: impl SqliteExecutor<'_>, user_id: &str, now: i64) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "UPDATE subscriptions SET expires_at = ?
         WHERE user_id = ? AND (expires_at IS NULL OR expires_at > ?)",
    )
    .bind(now)
    .bind(user_id)
    .bind(now)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn count_active(db: &SqlitePool, now: i64) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM subscriptions s JOIN users u ON u.id = s.user_id
         WHERE s.expires_at IS NULL OR s.expires_at > ?",
    )
    .bind(now)
    .fetch_one(db)
    .await
}
