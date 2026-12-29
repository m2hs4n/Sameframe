//! `orders` (PRODUCTION §7).

use serde::Serialize;
use sqlx::{FromRow, SqliteConnection, SqliteExecutor, SqlitePool};

use crate::room::protocol::UserRef;

/// An order joined with its buyer's display data (`NULL` when the account is gone).
#[derive(Debug, Clone, FromRow)]
pub struct OrderRow {
    pub id: String,
    pub user_id: Option<String>,
    pub plan_id: Option<String>,
    pub plan_name: String,
    pub amount_minor: i64,
    pub currency: String,
    pub period_days: i64,
    pub provider: String,
    pub status: String,
    pub reference: Option<String>,
    pub note: Option<String>,
    pub created_at: i64,
    pub paid_at: Option<i64>,
    pub user_username: Option<String>,
    pub user_name: Option<String>,
    pub user_color: Option<String>,
    pub user_email: Option<String>,
    pub user_guest: Option<bool>,
}

/// `UserRef & { username, email }` (admin responses).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderUser {
    #[serde(flatten)]
    pub user: UserRef,
    pub username: String,
    pub email: Option<String>,
}

/// The `Order` wire type.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    pub id: String,
    pub plan_id: Option<String>,
    pub plan_name: String,
    pub amount_minor: i64,
    pub currency: String,
    pub period_days: i64,
    pub provider: String,
    pub status: String,
    pub reference: Option<String>,
    pub note: Option<String>,
    pub created_at: i64,
    pub paid_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<Option<OrderUser>>,
}

impl OrderRow {
    pub fn is_pending(&self) -> bool {
        self.status == "pending"
    }

    /// The buyer's view: no admin note, no `user`.
    pub fn to_api(&self) -> Order {
        Order {
            note: None,
            user: None,
            ..self.to_admin_api()
        }
    }

    pub fn to_admin_api(&self) -> Order {
        let user = match (&self.user_id, &self.user_username, &self.user_name) {
            (Some(id), Some(username), Some(name)) => Some(OrderUser {
                user: UserRef {
                    id: id.clone(),
                    name: name.clone(),
                    avatar_color: self.user_color.clone().unwrap_or_default(),
                    guest: self.user_guest.unwrap_or(false),
                },
                username: username.clone(),
                email: self.user_email.clone(),
            }),
            _ => None,
        };
        Order {
            id: self.id.clone(),
            plan_id: self.plan_id.clone(),
            plan_name: self.plan_name.clone(),
            amount_minor: self.amount_minor,
            currency: self.currency.clone(),
            period_days: self.period_days,
            provider: self.provider.clone(),
            status: self.status.clone(),
            reference: self.reference.clone(),
            note: self.note.clone(),
            created_at: self.created_at,
            paid_at: self.paid_at,
            user: Some(user),
        }
    }
}

macro_rules! order_select {
    () => {
        "SELECT o.*, u.username AS user_username, u.display_name AS user_name,
                u.avatar_color AS user_color, u.email AS user_email,
                u.guest_room_id IS NOT NULL AS user_guest
         FROM orders o LEFT JOIN users u ON u.id = o.user_id "
    };
}

/// A new order. `paid_at` set means it is created paid.
pub struct NewOrder<'a> {
    pub user_id: &'a str,
    pub plan_id: &'a str,
    pub plan_name: &'a str,
    pub amount_minor: i64,
    pub currency: &'a str,
    pub period_days: i64,
    pub provider: &'a str,
    pub reference: Option<&'a str>,
    pub paid_at: Option<i64>,
}

pub async fn insert(
    tx: &mut SqliteConnection,
    id: &str,
    o: &NewOrder<'_>,
    now: i64,
) -> sqlx::Result<OrderRow> {
    sqlx::query(
        "INSERT INTO orders (id, user_id, plan_id, plan_name, amount_minor, currency,
             period_days, provider, status, reference, created_at, paid_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(o.user_id)
    .bind(o.plan_id)
    .bind(o.plan_name)
    .bind(o.amount_minor)
    .bind(o.currency)
    .bind(o.period_days)
    .bind(o.provider)
    .bind(if o.paid_at.is_some() {
        "paid"
    } else {
        "pending"
    })
    .bind(o.reference)
    .bind(now)
    .bind(o.paid_at)
    .execute(&mut *tx)
    .await?;
    get(&mut *tx, id).await?.ok_or(sqlx::Error::RowNotFound)
}

pub async fn get(db: impl SqliteExecutor<'_>, id: &str) -> sqlx::Result<Option<OrderRow>> {
    sqlx::query_as(concat!(order_select!(), "WHERE o.id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await
}

/// The user's orders, newest first.
pub async fn list_for_user(
    db: &SqlitePool,
    user_id: &str,
    limit: i64,
) -> sqlx::Result<Vec<OrderRow>> {
    sqlx::query_as(concat!(
        order_select!(),
        "WHERE o.user_id = ? ORDER BY o.created_at DESC, o.rowid DESC LIMIT ?"
    ))
    .bind(user_id)
    .bind(limit)
    .fetch_all(db)
    .await
}

/// Admin list: optional status filter and search (username, e-mail, reference, order id).
pub async fn list_admin(
    db: &SqlitePool,
    status: Option<&str>,
    q: Option<&str>,
    limit: i64,
) -> sqlx::Result<Vec<OrderRow>> {
    let like = q.map(|q| {
        let escaped = q
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{escaped}%")
    });
    sqlx::query_as(concat!(
        order_select!(),
        "WHERE (?1 IS NULL OR o.status = ?1)
           AND (?2 IS NULL OR o.id = ?3
                OR u.username LIKE ?2 ESCAPE '\\' OR u.email LIKE ?2 ESCAPE '\\'
                OR o.reference LIKE ?2 ESCAPE '\\')
         ORDER BY o.created_at DESC, o.rowid DESC LIMIT ?4"
    ))
    .bind(status)
    .bind(like)
    .bind(q)
    .bind(limit)
    .fetch_all(db)
    .await
}

/// Cancels the user's pending orders (a new one replaces them).
pub async fn cancel_pending_for_user(
    tx: &mut SqliteConnection,
    user_id: &str,
) -> sqlx::Result<u64> {
    let r = sqlx::query(
        "UPDATE orders SET status = 'cancelled' WHERE user_id = ? AND status = 'pending'",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    Ok(r.rows_affected())
}

/// Sets the buyer's reference on their own pending manual order.
pub async fn set_reference(
    db: &SqlitePool,
    id: &str,
    user_id: &str,
    reference: Option<&str>,
) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "UPDATE orders SET reference = ?
         WHERE id = ? AND user_id = ? AND status = 'pending' AND provider = 'manual'",
    )
    .bind(reference)
    .bind(id)
    .bind(user_id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// Stores the Checkout Session id of a pending Stripe order. `false` when the order is no
/// longer pending (a newer order replaced it meanwhile).
pub async fn set_stripe_session(db: &SqlitePool, id: &str, session_id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "UPDATE orders SET reference = ?
         WHERE id = ? AND status = 'pending' AND provider = 'stripe'",
    )
    .bind(session_id)
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// Cancels a pending order; `note` replaces the admin note when given.
pub async fn cancel(
    db: impl SqliteExecutor<'_>,
    id: &str,
    note: Option<&str>,
) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "UPDATE orders SET status = 'cancelled', note = COALESCE(?, note)
         WHERE id = ? AND status = 'pending'",
    )
    .bind(note)
    .bind(id)
    .execute(db)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// `pending` → `paid`. `false` when the order was not pending (nothing changed).
pub async fn mark_paid(
    tx: &mut SqliteConnection,
    id: &str,
    note: Option<&str>,
    now: i64,
) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "UPDATE orders SET status = 'paid', paid_at = ?, note = COALESCE(?, note)
         WHERE id = ? AND status = 'pending'",
    )
    .bind(now)
    .bind(note)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// Cancels pending orders created before `before`.
pub async fn cancel_stale(db: &SqlitePool, before: i64) -> sqlx::Result<u64> {
    let r = sqlx::query(
        "UPDATE orders SET status = 'cancelled' WHERE status = 'pending' AND created_at < ?",
    )
    .bind(before)
    .execute(db)
    .await?;
    Ok(r.rows_affected())
}

pub async fn count_pending(db: &SqlitePool) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM orders WHERE status = 'pending'")
        .fetch_one(db)
        .await
}

/// Revenue of paid orders per currency.
#[derive(Debug, Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Revenue {
    pub currency: String,
    pub last30_minor: i64,
    pub total_minor: i64,
}

pub async fn revenue(db: &SqlitePool, since: i64) -> sqlx::Result<Vec<Revenue>> {
    sqlx::query_as(
        "SELECT currency,
                COALESCE(SUM(CASE WHEN paid_at >= ? THEN amount_minor ELSE 0 END), 0)
                    AS last30_minor,
                COALESCE(SUM(amount_minor), 0) AS total_minor
         FROM orders WHERE status = 'paid' GROUP BY currency ORDER BY currency",
    )
    .bind(since)
    .fetch_all(db)
    .await
}
