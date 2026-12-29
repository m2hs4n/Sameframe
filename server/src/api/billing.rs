//! `/account` (both modes) and `/billing/*` (production only) — PRODUCTION §7, §10.3.

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::header::SET_COOKIE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Body;
use crate::auth::{AuthUser, session};
use crate::billing;
use crate::db;
use crate::db::orders::NewOrder;
use crate::db::users::UserRow;
use crate::entitlements::{self, Entitlement, Limits, Subscription};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::stripe;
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

pub fn production_router() -> Router<AppState> {
    Router::new()
        .route("/billing/orders", get(list_orders).post(create_order))
        .route("/billing/orders/{id}", get(get_order).patch(set_reference))
        .route("/billing/orders/{id}/cancel", post(cancel_order))
        .route("/billing/redeem", post(redeem))
        .layer(DefaultBodyLimit::max(SMALL_BODY))
        .merge(Router::new().route(
            "/billing/stripe/webhook",
            post(stripe_webhook).layer(DefaultBodyLimit::max(stripe::WEBHOOK_BODY_MAX)),
        ))
}

/// The `Account` wire type.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub email: Option<String>,
    pub subscription: Option<Subscription>,
    pub limits: Option<Limits>,
    pub usage: Usage,
    /// The operator's manual-payment text (PRODUCTION §7.2); `""` when manual payments are off
    /// or in private mode.
    pub payment_instructions: String,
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
    let payment_instructions = if state.config.mode.is_production() {
        let site = crate::site::load(&state.db).await?;
        if site.manual_payments {
            site.payment_instructions
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    Ok(Account {
        email: user.email.clone(),
        subscription: ent.subscription.clone(),
        limits: ent.limits,
        usage: Usage {
            storage_bytes,
            rooms,
        },
        payment_instructions,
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

/// `POST /account/delete` (PRODUCTION §3.1, §10.3): the password confirms it; the last admin
/// cannot leave.
async fn delete_account(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<DeleteAccount>,
) -> ApiResult<impl IntoResponse> {
    require_account(&auth)?;
    super::auth::check_password(&state, &auth.user, req.password).await?;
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

    let site = crate::site::load(&state.db).await?;
    let provider = choose_provider(&state, &site, req.provider.as_deref())?;
    let mut tx = billing::begin(&state.db).await?;
    // At most one pending order per user, whatever the provider: a new one replaces the
    // previous.
    db::orders::cancel_pending_for_user(&mut tx, user_id).await?;
    let row = db::orders::insert(
        &mut tx,
        &util::new_id(),
        &NewOrder { provider, ..order },
        now,
    )
    .await?;
    tx.commit().await?;
    if provider == "manual" {
        return Ok((StatusCode::CREATED, Json(json!({ "order": row.to_api() }))));
    }

    let (row, checkout_url) = start_checkout(&state, &auth.user, &site, row).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "order": row.to_api(), "checkoutUrl": checkout_url })),
    ))
}

/// The provider of a paid plan's order (PRODUCTION §7, §10.3): the one asked for if it is
/// available; otherwise Stripe when it is configured, else manual payment when it is on.
fn choose_provider(
    state: &AppState,
    site: &crate::site::SiteSettings,
    asked: Option<&str>,
) -> ApiResult<&'static str> {
    let unavailable = || ApiError::bad_request("This payment method is not available.");
    let stripe = state.config.stripe_enabled();
    let manual = site.manual_payments;
    match asked {
        Some("stripe") if stripe => Ok("stripe"),
        Some("manual") if manual => Ok("manual"),
        Some("stripe" | "manual") => Err(unavailable()),
        Some(_) => Err(ApiError::bad_request("Unknown payment method.")),
        None if stripe => Ok("stripe"),
        None if manual => Ok("manual"),
        None => Err(unavailable()),
    }
}

const PROVIDER_DOWN: &str = "The payment provider did not answer. Try again.";

/// Creates the Checkout Session of a fresh pending Stripe order and stores its id. When
/// Stripe cannot be reached or refuses, the order is cancelled and the buyer gets a
/// message without any of Stripe's details (those go to the log).
async fn start_checkout(
    state: &AppState,
    user: &UserRow,
    site: &crate::site::SiteSettings,
    row: db::orders::OrderRow,
) -> ApiResult<(db::orders::OrderRow, String)> {
    let (Some(key), Some(public)) = (
        state.config.stripe_secret_key.as_deref(),
        state.config.public_origin.as_deref(),
    ) else {
        return Err(ApiError::internal());
    };
    let product_name = format!("{} — {}", site.site_name, row.plan_name);
    let success_url = format!("{public}/billing?paid={}", row.id);
    let cancel_url = format!("{public}/billing?cancelled={}", row.id);
    let req = stripe::CheckoutRequest {
        order_id: &row.id,
        amount_minor: row.amount_minor,
        currency: &row.currency,
        product_name: &product_name,
        customer_email: user.email.as_deref(),
        success_url: &success_url,
        cancel_url: &cancel_url,
    };
    let result =
        stripe::create_checkout_session(&state.http, &state.config.stripe_api_base, key, &req)
            .await;
    let session = match result {
        Ok(s) => s,
        Err(e) => {
            let status = match &e {
                stripe::CheckoutError::Unreachable(err) => {
                    tracing::error!(order = %row.id, error = %err, "Stripe could not be reached");
                    StatusCode::SERVICE_UNAVAILABLE
                }
                stripe::CheckoutError::Refused { status, detail } => {
                    tracing::error!(order = %row.id, status, %detail, "Stripe refused the Checkout Session");
                    StatusCode::BAD_GATEWAY
                }
            };
            db::orders::cancel(
                &state.db,
                &row.id,
                Some("Stripe Checkout could not be started."),
            )
            .await?;
            let code = if status == StatusCode::BAD_GATEWAY {
                "bad_gateway"
            } else {
                "unavailable"
            };
            return Err(ApiError::new(status, code, PROVIDER_DOWN));
        }
    };
    if !db::orders::set_stripe_session(&state.db, &row.id, &session.id).await? {
        // Another order of this user replaced it while Stripe answered; the session will
        // simply expire unpaid.
        tracing::info!(order = %row.id, session = %session.id, "order replaced while its Checkout Session was created");
        return Err(ApiError::conflict(
            "This order was replaced by a newer one. Try again.",
        ));
    }
    let row = db::orders::get(&state.db, &row.id)
        .await?
        .ok_or_else(ApiError::internal)?;
    Ok((row, session.url))
}

async fn own_order(state: &AppState, auth: &AuthUser, id: &str) -> ApiResult<db::orders::OrderRow> {
    db::orders::get(&state.db, id)
        .await?
        .filter(|o| o.user_id.as_deref() == Some(auth.user.id.as_str()))
        .ok_or_else(|| ApiError::not_found("No such order."))
}

/// `GET /billing/orders/:id`: one of the caller's own orders (the billing page polls it
/// after a card payment).
async fn get_order(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    require_account(&auth)?;
    let order = own_order(&state, &auth, &id).await?;
    Ok(Json(json!({ "order": order.to_api() })))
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

// ------------------------------------------------------------------- Stripe webhook

/// `POST /billing/stripe/webhook` (PRODUCTION §7.4): no session, no `Origin`; the
/// `Stripe-Signature` header authenticates the raw body. The only thing that marks a
/// Stripe order paid.
///
/// Answers: `404` when the Stripe variables are not set (it keeps working without
/// `SAMEFRAME_PUBLIC_URL`, so orders already at Stripe are still settled), `400` when the
/// signature does not verify or the body is not an event, `500` on a database failure
/// (Stripe retries), otherwise `200` — also for events that match nothing, so that Stripe
/// stops retrying them.
async fn stripe_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult<Json<Value>> {
    let Some(secret) = state
        .config
        .stripe_webhook_secret
        .as_deref()
        .filter(|_| state.config.stripe_configured())
    else {
        return Err(ApiError::not_found("No such API endpoint."));
    };
    let header = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let now_secs = util::now_ms().div_euclid(1000);
    if let Err(e) = stripe::verify_signature(header, &body, secret, now_secs) {
        tracing::warn!(reason = ?e, "Stripe webhook with an invalid signature refused");
        return Err(ApiError::bad_request("Invalid signature."));
    }
    let event: stripe::Event =
        serde_json::from_slice(&body).map_err(|_| ApiError::bad_request("Not a Stripe event."))?;
    let received = || Json(json!({ "received": true }));
    let paid = match event.kind.as_str() {
        "checkout.session.completed" | "checkout.session.async_payment_succeeded" => true,
        "checkout.session.expired" | "checkout.session.async_payment_failed" => false,
        other => {
            tracing::debug!(event = %event.id, kind = other, "Stripe event ignored");
            return Ok(received());
        }
    };
    let Ok(session) = serde_json::from_value::<stripe::SessionObject>(event.data.object.clone())
    else {
        tracing::warn!(event = %event.id, kind = %event.kind, "Stripe event without a readable Checkout Session ignored");
        return Ok(received());
    };
    if paid {
        on_session_paid(&state, &event, &session).await?;
    } else {
        on_session_failed(&state, &event, &session).await?;
    }
    Ok(received())
}

/// The Stripe order a Checkout Session belongs to: found by `client_reference_id` and
/// holding this session's id. `None` (logged) when nothing matches.
async fn order_of_session(
    state: &AppState,
    event: &stripe::Event,
    session: &stripe::SessionObject,
) -> ApiResult<Option<db::orders::OrderRow>> {
    let Some(order_id) = session.client_reference_id.as_deref() else {
        tracing::warn!(event = %event.id, session = %session.id, "Stripe session without client_reference_id ignored");
        return Ok(None);
    };
    let order = db::orders::get(&state.db, order_id).await?;
    match order {
        Some(o)
            if o.provider == "stripe" && o.reference.as_deref() == Some(session.id.as_str()) =>
        {
            Ok(Some(o))
        }
        Some(_) => {
            tracing::warn!(event = %event.id, order = %order_id, session = %session.id, "Stripe session does not match the order's provider or session id; ignored");
            Ok(None)
        }
        None => {
            tracing::warn!(event = %event.id, order = %order_id, session = %session.id, "Stripe session for an unknown order ignored");
            Ok(None)
        }
    }
}

async fn on_session_paid(
    state: &AppState,
    event: &stripe::Event,
    session: &stripe::SessionObject,
) -> ApiResult<()> {
    if session.payment_status.as_deref() != Some("paid") {
        // A delayed payment method: `async_payment_succeeded` follows when it clears.
        tracing::info!(event = %event.id, session = %session.id, status = ?session.payment_status, "Stripe session completed but not paid yet");
        return Ok(());
    }
    let Some(order) = order_of_session(state, event, session).await? else {
        return Ok(());
    };
    let amount_ok = session.amount_total == Some(order.amount_minor);
    let currency_ok = session
        .currency
        .as_deref()
        .is_some_and(|c| c.eq_ignore_ascii_case(&order.currency));
    if !amount_ok || !currency_ok {
        tracing::warn!(
            event = %event.id, order = %order.id, session = %session.id,
            amount = ?session.amount_total, currency = ?session.currency,
            expected_amount = order.amount_minor, expected_currency = %order.currency,
            "Stripe payment does not match the order's amount or currency; not applied — check it in the Stripe dashboard"
        );
        return Ok(());
    }
    match order.status.as_str() {
        "paid" => return Ok(()),
        "pending" => {}
        _ => {
            warn_late_payment(event, &order.id, &session.id);
            return Ok(());
        }
    }
    let note = format!("Paid through Stripe Checkout ({}).", session.id);
    match billing::mark_paid(&state.db, &order.id, Some(&note)).await {
        Ok(o) => {
            tracing::info!(order = %o.id, session = %session.id, "Stripe order paid");
            Ok(())
        }
        // Cancelled meanwhile, plan or account gone: nothing a retry would change.
        Err(e) if e.status == StatusCode::CONFLICT || e.status == StatusCode::NOT_FOUND => {
            warn_late_payment(event, &order.id, &session.id);
            tracing::warn!(order = %order.id, reason = %e.message, "Stripe payment could not be applied");
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// A payment for an order that can no longer take it: the operator refunds or grants by
/// hand.
fn warn_late_payment(event: &stripe::Event, order_id: &str, session_id: &str) {
    tracing::warn!(
        event = %event.id, order = %order_id, session = %session_id,
        "Stripe reports a payment for an order that is no longer pending; nothing was applied — refund it or grant the plan by hand"
    );
}

async fn on_session_failed(
    state: &AppState,
    event: &stripe::Event,
    session: &stripe::SessionObject,
) -> ApiResult<()> {
    let Some(order) = order_of_session(state, event, session).await? else {
        return Ok(());
    };
    let note = match event.kind.as_str() {
        "checkout.session.expired" => "Stripe Checkout expired.",
        _ => "Stripe payment failed.",
    };
    if db::orders::cancel(&state.db, &order.id, Some(note)).await? {
        tracing::info!(order = %order.id, session = %session.id, kind = %event.kind, "Stripe order cancelled");
    }
    Ok(())
}
