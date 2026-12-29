//! `plans` (PRODUCTION §4.1).

use std::collections::HashMap;

use serde::Serialize;
use sqlx::{FromRow, SqliteConnection, SqliteExecutor, SqlitePool};

#[derive(Debug, Clone, FromRow)]
pub struct PlanRow {
    pub id: String,
    pub name: String,
    pub description: String,
    /// JSON array of strings.
    pub perks: String,
    pub price_minor: i64,
    pub currency: String,
    pub period_days: i64,
    pub storage_mb: i64,
    pub max_viewers: i64,
    pub max_rooms: i64,
    pub downloads: bool,
    pub calls: bool,
    pub public_links: bool,
    pub visible: bool,
    pub highlight: bool,
    pub sort: i64,
    pub created_at: i64,
}

/// The `Plan` wire type.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub id: String,
    pub name: String,
    pub description: String,
    pub perks: Vec<String>,
    pub price_minor: i64,
    pub currency: String,
    pub period_days: i64,
    pub storage_mb: i64,
    pub max_viewers: i64,
    pub max_rooms: i64,
    pub downloads: bool,
    pub calls: bool,
    pub public_links: bool,
    pub visible: bool,
    pub highlight: bool,
    pub sort: i64,
    pub created_at: i64,
    /// Admin responses only: active subscriptions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscribers: Option<i64>,
}

/// The values of a plan an admin sets (everything but `id` and `createdAt`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlanFields {
    pub name: String,
    pub description: String,
    pub perks: Vec<String>,
    pub price_minor: i64,
    pub currency: String,
    pub period_days: i64,
    pub storage_mb: i64,
    pub max_viewers: i64,
    pub max_rooms: i64,
    pub downloads: bool,
    pub calls: bool,
    pub public_links: bool,
    pub visible: bool,
    pub highlight: bool,
    pub sort: i64,
}

const MB: i64 = 1024 * 1024;

impl PlanRow {
    pub fn perks(&self) -> Vec<String> {
        serde_json::from_str(&self.perks).unwrap_or_default()
    }

    /// `storageMb` in bytes (1 MB = 2^20 bytes, like the other `*_MB` settings).
    pub fn storage_bytes(&self) -> i64 {
        self.storage_mb.saturating_mul(MB)
    }

    pub fn is_free(&self) -> bool {
        self.price_minor == 0
    }

    pub fn fields(&self) -> PlanFields {
        PlanFields {
            name: self.name.clone(),
            description: self.description.clone(),
            perks: self.perks(),
            price_minor: self.price_minor,
            currency: self.currency.clone(),
            period_days: self.period_days,
            storage_mb: self.storage_mb,
            max_viewers: self.max_viewers,
            max_rooms: self.max_rooms,
            downloads: self.downloads,
            calls: self.calls,
            public_links: self.public_links,
            visible: self.visible,
            highlight: self.highlight,
            sort: self.sort,
        }
    }

    pub fn to_api(&self, subscribers: Option<i64>) -> Plan {
        Plan {
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            perks: self.perks(),
            price_minor: self.price_minor,
            currency: self.currency.clone(),
            period_days: self.period_days,
            storage_mb: self.storage_mb,
            max_viewers: self.max_viewers,
            max_rooms: self.max_rooms,
            downloads: self.downloads,
            calls: self.calls,
            public_links: self.public_links,
            visible: self.visible,
            highlight: self.highlight,
            sort: self.sort,
            created_at: self.created_at,
            subscribers,
        }
    }
}

pub async fn get(db: impl SqliteExecutor<'_>, id: &str) -> sqlx::Result<Option<PlanRow>> {
    sqlx::query_as("SELECT * FROM plans WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
}

/// Every plan, in pricing-page order.
pub async fn list(db: &SqlitePool) -> sqlx::Result<Vec<PlanRow>> {
    sqlx::query_as("SELECT * FROM plans ORDER BY sort, price_minor, created_at")
        .fetch_all(db)
        .await
}

/// Visible plans by `sort`, then price.
pub async fn list_visible(db: &SqlitePool) -> sqlx::Result<Vec<PlanRow>> {
    sqlx::query_as("SELECT * FROM plans WHERE visible = 1 ORDER BY sort, price_minor, created_at")
        .fetch_all(db)
        .await
}

/// Active subscriptions per plan id.
pub async fn subscriber_counts(db: &SqlitePool, now: i64) -> sqlx::Result<HashMap<String, i64>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT plan_id, COUNT(*) FROM subscriptions
         WHERE plan_id IS NOT NULL AND (expires_at IS NULL OR expires_at > ?)
         GROUP BY plan_id",
    )
    .bind(now)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

pub async fn active_subscribers(
    db: impl SqliteExecutor<'_>,
    plan_id: &str,
    now: i64,
) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM subscriptions
         WHERE plan_id = ? AND (expires_at IS NULL OR expires_at > ?)",
    )
    .bind(plan_id)
    .bind(now)
    .fetch_one(db)
    .await
}

/// Inserts or rewrites the plan `id`; a highlighted plan clears the flag on the others.
pub async fn save(
    tx: &mut SqliteConnection,
    id: &str,
    f: &PlanFields,
    now: i64,
) -> sqlx::Result<PlanRow> {
    if f.highlight {
        sqlx::query("UPDATE plans SET highlight = 0 WHERE id != ? AND highlight = 1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let perks = serde_json::to_string(&f.perks).expect("strings serialise");
    sqlx::query_as(
        "INSERT INTO plans (id, name, description, perks, price_minor, currency, period_days,
             storage_mb, max_viewers, max_rooms, downloads, calls, public_links, visible,
             highlight, sort, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name,
             description = excluded.description, perks = excluded.perks,
             price_minor = excluded.price_minor, currency = excluded.currency,
             period_days = excluded.period_days, storage_mb = excluded.storage_mb,
             max_viewers = excluded.max_viewers, max_rooms = excluded.max_rooms,
             downloads = excluded.downloads, calls = excluded.calls,
             public_links = excluded.public_links, visible = excluded.visible,
             highlight = excluded.highlight, sort = excluded.sort
         RETURNING *",
    )
    .bind(id)
    .bind(&f.name)
    .bind(&f.description)
    .bind(perks)
    .bind(f.price_minor)
    .bind(&f.currency)
    .bind(f.period_days)
    .bind(f.storage_mb)
    .bind(f.max_viewers)
    .bind(f.max_rooms)
    .bind(f.downloads)
    .bind(f.calls)
    .bind(f.public_links)
    .bind(f.visible)
    .bind(f.highlight)
    .bind(f.sort)
    .bind(now)
    .fetch_one(&mut *tx)
    .await
}

pub async fn delete(db: impl SqliteExecutor<'_>, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("DELETE FROM plans WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}
