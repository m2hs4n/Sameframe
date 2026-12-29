//! Orders → subscriptions (PRODUCTION §4.2, §7). Every way of paying (free, manual, voucher,
//! admin grant, later Stripe) ends here, in one database transaction.

use sqlx::{SqliteConnection, SqlitePool};

use crate::db;
use crate::db::orders::{NewOrder, OrderRow};
use crate::db::plans::PlanRow;
use crate::error::{ApiError, ApiResult};
use crate::util;

pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Pending orders older than this are cancelled by the hourly task (§7.2).
pub const PENDING_ORDER_TTL_MS: i64 = 14 * DAY_MS;

/// `BEGIN IMMEDIATE`: billing transactions read, then write; taking the write lock up
/// front avoids `SQLITE_BUSY` when two of them meet.
pub async fn begin(db: &SqlitePool) -> sqlx::Result<sqlx::Transaction<'static, sqlx::Sqlite>> {
    db.begin_with("BEGIN IMMEDIATE").await
}

/// Applies one paid period of `plan` to the user (§4.2):
/// - an active subscription to the same plan: limits refreshed from the plan, `expiresAt`
///   moved forward by the period (stays never-expiring; becomes so if the period is 0);
/// - otherwise the subscription is replaced, starting now.
pub async fn apply_plan(
    tx: &mut SqliteConnection,
    user_id: &str,
    plan: &PlanRow,
    period_days: i64,
    now: i64,
) -> sqlx::Result<()> {
    let period = period_days.max(0).saturating_mul(DAY_MS);
    let current = db::subscriptions::get(&mut *tx, user_id).await?;
    let (started_at, expires_at) = match current {
        Some(s) if s.is_active(now) && s.plan_id.as_deref() == Some(plan.id.as_str()) => {
            let expires = match (period_days, s.expires_at) {
                (0, _) | (_, None) => None,
                (_, Some(e)) => Some(e.saturating_add(period)),
            };
            (s.started_at, expires)
        }
        _ => (now, (period_days > 0).then(|| now.saturating_add(period))),
    };
    db::subscriptions::put(tx, user_id, plan, started_at, expires_at).await
}

/// Creates an order that is paid at once (free plans, vouchers, admin grants) and applies
/// it — call inside a transaction.
pub async fn create_paid(
    tx: &mut SqliteConnection,
    order: &NewOrder<'_>,
    plan: &PlanRow,
    now: i64,
) -> sqlx::Result<OrderRow> {
    let row = db::orders::insert(
        tx,
        &util::new_id(),
        &NewOrder {
            paid_at: Some(now),
            ..*order
        },
        now,
    )
    .await?;
    apply_plan(tx, order.user_id, plan, order.period_days, now).await?;
    Ok(row)
}

/// Marks a pending order paid and applies its subscription, exactly once (§7). An order
/// that is already paid is returned unchanged. This is also what the Stripe webhook will
/// call.
pub async fn mark_paid(db: &SqlitePool, order_id: &str, note: Option<&str>) -> ApiResult<OrderRow> {
    let now = util::now_ms();
    let mut tx = begin(db).await?;
    let order = db::orders::get(&mut *tx, order_id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such order."))?;
    match order.status.as_str() {
        "paid" => return Ok(order),
        "pending" => {}
        _ => return Err(ApiError::conflict("This order was cancelled.")),
    }
    let Some(user_id) = order.user_id.as_deref() else {
        return Err(ApiError::conflict("The buyer's account no longer exists."));
    };
    let plan = match order.plan_id.as_deref() {
        Some(id) => db::plans::get(&mut *tx, id).await?,
        None => None,
    };
    let Some(plan) = plan else {
        return Err(ApiError::conflict(
            "The plan of this order no longer exists; cancel the order instead.",
        ));
    };
    if !db::orders::mark_paid(&mut tx, order_id, note, now).await? {
        // Cannot happen under the immediate transaction; be safe anyway.
        return Err(ApiError::conflict("This order is no longer pending."));
    }
    apply_plan(&mut tx, user_id, &plan, order.period_days, now).await?;
    let order = db::orders::get(&mut *tx, order_id)
        .await?
        .ok_or_else(ApiError::internal)?;
    tx.commit().await?;
    Ok(order)
}

/// Cancels pending orders older than 14 days (the hourly task).
pub async fn cancel_stale_orders(db: &SqlitePool, now: i64) -> sqlx::Result<u64> {
    db::orders::cancel_stale(db, now - PENDING_ORDER_TTL_MS).await
}
