//! `/account` (both modes) and `/billing/*` (hosted only) — HOSTED §7, §10.3.

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::header::SET_COOKIE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Body;
use crate::auth::{AuthUser, password, session};
use crate::billing;
use crate::db;
use crate::db::orders::NewOrder;
use crate::db::users::UserRow;
use crate::entitlements::{self, Entitlement, Limits, Subscription};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::util;

const SMALL_BODY: usize = 8 * 1024;
const OWN_ORDERS_LIMIT: i64 = 50;
const REFERENCE_MAX: usize = 200;

pub fn router() -> Router<AppState> {
    Router::new().route("/account", get(account)).route(
        "/account/delete",
        post(delete_account).layer(DefaultBodyLimit::max(SMALL_BODY)),
    )
}

pub fn hosted_router() -> Router<AppState> {
    Router::new()
        .route("/billing/orders", get(list_orders).post(create_order))
        .route("/billing/orders/{id}", patch(set_reference))
        .route("/billing/orders/{id}/cancel", post(cancel_order))
        .route("/billing/redeem", post(redeem))
        .layer(DefaultBodyLimit::max(SMALL_BODY))
}

/// The `Account` wire type.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub email: Option<String>,
    pub subscription: Option<Subscription>,
    pub limits: Option<Limits>,
    pub usage: Usage,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub storage_bytes: i64,
    pub rooms: i64,
}

pub async fn account_of(state: &AppState, user: &UserRow, ent: &Entitlement) -> ApiResult<Account> {
    let (storage_bytes, rooms) = tokio::try_join!(
        entitlements::storage_used(&state.db, &state.downloads, &user.id),
        entitlements::rooms_owned(&state.db, &user.id)
    )?;
    Ok(Account {
        email: user.email.clone(),
        subscription: ent.subscription.clone(),
        limits: ent.limits,
        usage: Usage {
            storage_bytes,
            rooms,
        },
    })
}

/// Billing and account endpoints are for accounts, not guests.
fn require_account(auth: &AuthUser) -> ApiResult<()> {
    if auth.user.is_guest() {
        Err(ApiError::forbidden("Guests have no account."))
    } else {
        Ok(())
    }
}

async fn account(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<Account>> {
    require_account(&auth)?;
    Ok(Json(
        account_of(&state, &auth.user, &auth.entitlement).await?,
    ))
}

#[derive(Deserialize)]
struct DeleteAccount {
    password: String,
}

/// `POST /account/delete` (HOSTED §3.1, §10.3): the password confirms it; the last admin
/// cannot leave.
async fn delete_account(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<DeleteAccount>,
) -> ApiResult<impl IntoResponse> {
    require_account(&auth)?;
    if !password::verify(req.password, Some(auth.user.password_hash.clone())).await {
        return Err(super::auth::wrong_password());
    }
    super::admin::ensure_not_last_admin(&state, &auth.user).await?;
    super::admin::delete_account(&state, &auth.user).await?;
    let mut h = HeaderMap::new();
    h.insert(SET_COOKIE, session::clear_cookie(&state));
    Ok((StatusCode::NO_CONTENT, h))
}

async fn list_orders(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<Value>> {
    require_account(&auth)?;
    let orders: Vec<_> = db::orders::list_for_user(&state.db, &auth.user.id, OWN_ORDERS_LIMIT)
        .await?
        .iter()
        .map(|o| o.to_api())
        .collect();
    Ok(Json(json!({ "orders": orders })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateOrder {
    plan_id: String,
    provider: Option<String>,
}

async fn create_order(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<CreateOrder>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require_account(&auth)?;
    let plan = db::plans::get(&state.db, &req.plan_id)
        .await?
        .filter(|p| p.visible)
        .ok_or_else(|| ApiError::not_found("This plan does not exist."))?;
    let now = util::now_ms();
    let user_id = auth.user.id.as_str();
    let order = NewOrder {
        user_id,
        plan_id: &plan.id,
        plan_name: &plan.name,
        amount_minor: plan.price_minor,
        currency: &plan.currency,
        period_days: plan.period_days,
        provider: "free",
        reference: None,
        paid_at: None,
    };

    if plan.is_free() {
        let mut tx = billing::begin(&state.db).await?;
        let current = db::subscriptions::get(&mut *tx, user_id).await?;
        if current.is_some_and(|s| s.is_active(now) && s.plan_id.as_deref() == Some(&plan.id)) {
            return Err(ApiError::conflict(
                "You already have this free plan. It can be taken again once it ends.",
            ));
        }
        let row = billing::create_paid(&mut tx, &order, &plan, now).await?;
        tx.commit().await?;
        return Ok((StatusCode::CREATED, Json(json!({ "order": row.to_api() }))));
    }

    let unavailable = || ApiError::bad_request("This payment method is not available.");
    let site = crate::site::load(&state.db).await?;
    // Stripe (§7.4) is a later task: until then the default is manual payment, and asking
    // for Stripe explicitly is refused like any unavailable method.
    let provider = req.provider.as_deref().unwrap_or("manual");
    match provider {
        "manual" if site.manual_payments => {}
        "manual" | "stripe" => return Err(unavailable()),
        _ => return Err(ApiError::bad_request("Unknown payment method.")),
    }
    let mut tx = billing::begin(&state.db).await?;
    // At most one pending order per user: a new one replaces the previous.
    db::orders::cancel_pending_for_user(&mut tx, user_id).await?;
    let row = db::orders::insert(
        &mut tx,
        &util::new_id(),
        &NewOrder {
            provider: "manual",
            ..order
        },
        now,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "order": row.to_api() }))))
}

async fn own_order(state: &AppState, auth: &AuthUser, id: &str) -> ApiResult<db::orders::OrderRow> {
    db::orders::get(&state.db, id)
        .await?
        .filter(|o| o.user_id.as_deref() == Some(auth.user.id.as_str()))
        .ok_or_else(|| ApiError::not_found("No such order."))
}

#[derive(Deserialize)]
struct SetReference {
    reference: Option<String>,
}

async fn set_reference(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Body(req): Body<SetReference>,
) -> ApiResult<Json<Value>> {
    require_account(&auth)?;
    let order = own_order(&state, &auth, &id).await?;
    let reference = req.reference.as_deref().map(str::trim).unwrap_or("");
    if reference.chars().count() > REFERENCE_MAX || reference.chars().any(char::is_control) {
        return Err(ApiError::bad_request(format!(
            "The reference may be at most {REFERENCE_MAX} characters on one line."
        )));
    }
    let reference = (!reference.is_empty()).then_some(reference);
    if !db::orders::set_reference(&state.db, &order.id, &auth.user.id, reference).await? {
        return Err(ApiError::conflict(
            "Only a pending order paid by transfer can take a reference.",
        ));
    }
    let order = own_order(&state, &auth, &id).await?;
    Ok(Json(json!({ "order": order.to_api() })))
}

async fn cancel_order(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    require_account(&auth)?;
    let order = own_order(&state, &auth, &id).await?;
    if !db::orders::cancel(&state.db, &order.id, None).await? {
        return Err(ApiError::conflict("Only a pending order can be cancelled."));
    }
    let order = own_order(&state, &auth, &id).await?;
    Ok(Json(json!({ "order": order.to_api() })))
}

#[derive(Deserialize)]
struct Redeem {
    code: String,
}

async fn redeem(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<Redeem>,
) -> ApiResult<Json<Value>> {
    require_account(&auth)?;
    let now = util::now_ms();
    if !state.redeem_limiter.hit(&auth.user.id, now) {
        return Err(ApiError::rate_limited(
            "Too many attempts. Try again in a few minutes.",
        ));
    }
    // Wrong, used-up, expired and already-redeemed codes all look the same.
    let invalid = || ApiError::not_found("This code is not valid.");
    let code = db::vouchers::normalize_code(&req.code).ok_or_else(invalid)?;
    let mut tx = billing::begin(&state.db).await?;
    let voucher = db::vouchers::get(&mut *tx, &code)
        .await?
        .ok_or_else(invalid)?;
    let plan = match voucher.plan_id.as_deref() {
        Some(id) => db::plans::get(&mut *tx, id).await?,
        None => None,
    }
    .ok_or_else(invalid)?;
    if !db::vouchers::consume(&mut tx, &code, &auth.user.id, now).await? {
        return Err(invalid());
    }
    let shown = db::vouchers::format_code(&code);
    let order = billing::create_paid(
        &mut tx,
        &NewOrder {
            user_id: &auth.user.id,
            plan_id: &plan.id,
            plan_name: &plan.name,
            amount_minor: 0,
            currency: &plan.currency,
            period_days: voucher.period_days.unwrap_or(plan.period_days),
            provider: "voucher",
            reference: Some(&shown),
            paid_at: None,
        },
        &plan,
        now,
    )
    .await?;
    tx.commit().await?;
    let ent = entitlements::of(&state.db, state.config.mode, &auth.user).await?;
    let account = account_of(&state, &auth.user, &ent).await?;
    Ok(Json(json!({ "order": order.to_api(), "account": account })))
}
