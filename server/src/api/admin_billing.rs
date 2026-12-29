//! Production-only admin endpoints (PRODUCTION §10.4): plans, orders, vouchers and plan grants.
//! The router is mounted only in production mode, so all of this answers `404` in private mode.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Body;
use super::admin::admin_user_view;
use crate::auth::AdminUser;
use crate::billing::{self, DAY_MS};
use crate::db;
use crate::db::orders::NewOrder;
use crate::db::plans::{PlanFields, PlanRow};
use crate::db::vouchers::VoucherRow;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::util;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin/plans", get(list_plans).post(create_plan))
        .route("/admin/plans/{id}", patch(update_plan).delete(delete_plan))
        .route("/admin/orders", get(list_orders))
        .route("/admin/orders/{id}/paid", post(order_paid))
        .route("/admin/orders/{id}/cancel", post(order_cancel))
        .route("/admin/vouchers", get(list_vouchers).post(create_vouchers))
        .route("/admin/vouchers/{code}", delete(delete_voucher))
        .route("/admin/users/{id}/subscription", post(grant))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

// ---- plans ------------------------------------------------------------------------------

/// A plan as sent by the admin UI; every field optional (create fills in defaults for
/// the optional ones and requires the rest, `PATCH` keeps what is missing).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlanInput {
    name: Option<String>,
    description: Option<String>,
    perks: Option<Vec<String>>,
    price_minor: Option<i64>,
    currency: Option<String>,
    period_days: Option<i64>,
    storage_mb: Option<i64>,
    max_viewers: Option<i64>,
    max_rooms: Option<i64>,
    downloads: Option<bool>,
    calls: Option<bool>,
    public_links: Option<bool>,
    visible: Option<bool>,
    highlight: Option<bool>,
    sort: Option<i64>,
}

const PLAN_STORAGE_MB_MAX: i64 = 10_000_000;

fn plain_line(s: &str) -> bool {
    !s.chars().any(char::is_control)
}

/// Checks every field of a plan (PRODUCTION §4.1); errors carry the field.
pub fn validate_plan(mut f: PlanFields) -> ApiResult<PlanFields> {
    let bad = |field: &'static str, what: &str| Err(ApiError::invalid(field, what));
    f.name = f.name.trim().to_owned();
    if !(1..=40).contains(&f.name.chars().count()) || !plain_line(&f.name) {
        return bad("name", "1–40 characters on one line.");
    }
    f.description = f.description.trim().to_owned();
    if f.description.chars().count() > 200 || !plain_line(&f.description) {
        return bad("description", "at most 200 characters on one line.");
    }
    f.perks = f.perks.iter().map(|p| p.trim().to_owned()).collect();
    if f.perks.len() > 8
        || f.perks
            .iter()
            .any(|p| !(1..=80).contains(&p.chars().count()) || !plain_line(p))
    {
        return bad("perks", "at most 8 lines of 1–80 characters.");
    }
    if f.price_minor < 0 {
        return bad(
            "priceMinor",
            "a whole number ≥ 0 in the currency's smallest unit.",
        );
    }
    f.currency = f.currency.trim().to_ascii_uppercase();
    if f.currency.len() != 3 || !f.currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return bad("currency", "a three-letter ISO 4217 code such as USD.");
    }
    if !(f.period_days == 0 || (1..=3650).contains(&f.period_days)) {
        return bad("periodDays", "0 (never expires) or 1–3650.");
    }
    if !(0..=PLAN_STORAGE_MB_MAX).contains(&f.storage_mb) {
        return bad("storageMb", "0–10000000.");
    }
    if !(1..=500).contains(&f.max_viewers) {
        return bad("maxViewers", "1–500.");
    }
    if !(1..=100).contains(&f.max_rooms) {
        return bad("maxRooms", "1–100.");
    }
    if !(-1_000_000..=1_000_000).contains(&f.sort) {
        return bad("sort", "−1000000–1000000.");
    }
    Ok(f)
}

impl PlanInput {
    fn merge(self, base: PlanFields) -> PlanFields {
        PlanFields {
            name: self.name.unwrap_or(base.name),
            description: self.description.unwrap_or(base.description),
            perks: self.perks.unwrap_or(base.perks),
            price_minor: self.price_minor.unwrap_or(base.price_minor),
            currency: self.currency.unwrap_or(base.currency),
            period_days: self.period_days.unwrap_or(base.period_days),
            storage_mb: self.storage_mb.unwrap_or(base.storage_mb),
            max_viewers: self.max_viewers.unwrap_or(base.max_viewers),
            max_rooms: self.max_rooms.unwrap_or(base.max_rooms),
            downloads: self.downloads.unwrap_or(base.downloads),
            calls: self.calls.unwrap_or(base.calls),
            public_links: self.public_links.unwrap_or(base.public_links),
            visible: self.visible.unwrap_or(base.visible),
            highlight: self.highlight.unwrap_or(base.highlight),
            sort: self.sort.unwrap_or(base.sort),
        }
    }
}

async fn plan_json(state: &AppState, p: &PlanRow) -> ApiResult<Value> {
    let n = db::plans::active_subscribers(&state.db, &p.id, util::now_ms()).await?;
    Ok(json!({ "plan": p.to_api(Some(n)) }))
}

async fn list_plans(State(state): State<AppState>, _: AdminUser) -> ApiResult<Json<Value>> {
    let counts = db::plans::subscriber_counts(&state.db, util::now_ms()).await?;
    let plans: Vec<_> = db::plans::list(&state.db)
        .await?
        .iter()
        .map(|p| p.to_api(Some(counts.get(&p.id).copied().unwrap_or(0))))
        .collect();
    Ok(Json(json!({ "plans": plans })))
}

async fn create_plan(
    State(state): State<AppState>,
    _: AdminUser,
    Body(req): Body<PlanInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let missing = |f: &'static str| ApiError::invalid(f, "required.");
    let base = PlanFields {
        name: req.name.clone().ok_or_else(|| missing("name"))?,
        description: String::new(),
        perks: Vec::new(),
        price_minor: req.price_minor.ok_or_else(|| missing("priceMinor"))?,
        currency: req.currency.clone().ok_or_else(|| missing("currency"))?,
        period_days: req.period_days.ok_or_else(|| missing("periodDays"))?,
        storage_mb: req.storage_mb.ok_or_else(|| missing("storageMb"))?,
        max_viewers: req.max_viewers.ok_or_else(|| missing("maxViewers"))?,
        max_rooms: req.max_rooms.ok_or_else(|| missing("maxRooms"))?,
        downloads: false,
        calls: false,
        public_links: false,
        visible: true,
        highlight: false,
        sort: 0,
    };
    let fields = validate_plan(req.merge(base))?;
    let mut tx = billing::begin(&state.db).await?;
    let row = db::plans::save(&mut tx, &util::new_id(), &fields, util::now_ms()).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(plan_json(&state, &row).await?)))
}

async fn update_plan(
    State(state): State<AppState>,
    _: AdminUser,
    Path(id): Path<String>,
    Body(req): Body<PlanInput>,
) -> ApiResult<Json<Value>> {
    let mut tx = billing::begin(&state.db).await?;
    let current = db::plans::get(&mut *tx, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such plan."))?;
    let fields = validate_plan(req.merge(current.fields()))?;
    // Subscriptions keep the limits they were bought with (§4.2): nothing else changes.
    let row = db::plans::save(&mut tx, &id, &fields, current.created_at).await?;
    tx.commit().await?;
    Ok(Json(plan_json(&state, &row).await?))
}

async fn delete_plan(
    State(state): State<AppState>,
    _: AdminUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let mut tx = billing::begin(&state.db).await?;
    if db::plans::get(&mut *tx, &id).await?.is_none() {
        return Err(ApiError::not_found("No such plan."));
    }
    if db::plans::active_subscribers(&mut *tx, &id, util::now_ms()).await? > 0 {
        return Err(ApiError::conflict(
            "This plan has active subscribers. Hide it instead, or wait until they end.",
        ));
    }
    db::plans::delete(&mut *tx, &id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- orders -----------------------------------------------------------------------------

const ADMIN_ORDERS_LIMIT: i64 = 200;
const NOTE_MAX: usize = 500;

#[derive(Deserialize)]
struct OrderQuery {
    status: Option<String>,
    q: Option<String>,
}

async fn list_orders(
    State(state): State<AppState>,
    _: AdminUser,
    Query(query): Query<OrderQuery>,
) -> ApiResult<Json<Value>> {
    let status = query.status.as_deref().filter(|s| !s.is_empty());
    if let Some(s) = status
        && !matches!(s, "pending" | "paid" | "cancelled")
    {
        return Err(ApiError::bad_request("status: pending, paid or cancelled."));
    }
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(|q| q.chars().take(200).collect::<String>());
    let orders: Vec<_> =
        db::orders::list_admin(&state.db, status, q.as_deref(), ADMIN_ORDERS_LIMIT)
            .await?
            .iter()
            .map(|o| o.to_admin_api())
            .collect();
    Ok(Json(json!({ "orders": orders })))
}

#[derive(Deserialize, Default)]
struct NoteReq {
    note: Option<String>,
}

/// The optional `{ note? }` body: empty bodies are allowed.
fn note_body(bytes: &Bytes) -> ApiResult<Option<String>> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let req: NoteReq = serde_json::from_slice(bytes)
        .map_err(|_| ApiError::bad_request("The body must be { \"note\"?: string }."))?;
    validate_note(req.note)
}

fn validate_note(note: Option<String>) -> ApiResult<Option<String>> {
    let Some(n) = note else { return Ok(None) };
    let n = n.trim().to_owned();
    if n.chars().count() > NOTE_MAX {
        return Err(ApiError::invalid(
            "note",
            format!("at most {NOTE_MAX} characters."),
        ));
    }
    Ok((!n.is_empty()).then_some(n))
}

async fn order_paid(
    State(state): State<AppState>,
    _: AdminUser,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    let note = note_body(&body)?;
    let order = billing::mark_paid(&state.db, &id, note.as_deref()).await?;
    Ok(Json(json!({ "order": order.to_admin_api() })))
}

async fn order_cancel(
    State(state): State<AppState>,
    _: AdminUser,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<Json<Value>> {
    let note = note_body(&body)?;
    let not_found = || ApiError::not_found("No such order.");
    db::orders::get(&state.db, &id)
        .await?
        .ok_or_else(not_found)?;
    if !db::orders::cancel(&state.db, &id, note.as_deref()).await? {
        return Err(ApiError::conflict("Only a pending order can be cancelled."));
    }
    let order = db::orders::get(&state.db, &id)
        .await?
        .ok_or_else(not_found)?;
    Ok(Json(json!({ "order": order.to_admin_api() })))
}

// ---- vouchers ---------------------------------------------------------------------------

async fn list_vouchers(State(state): State<AppState>, _: AdminUser) -> ApiResult<Json<Value>> {
    let vouchers: Vec<_> = db::vouchers::list(&state.db)
        .await?
        .iter()
        .map(VoucherRow::to_api)
        .collect();
    Ok(Json(json!({ "vouchers": vouchers })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateVouchers {
    plan_id: String,
    count: Option<i64>,
    max_uses: Option<i64>,
    period_days: Option<i64>,
    expires_in_days: Option<i64>,
    note: Option<String>,
}

async fn create_vouchers(
    State(state): State<AppState>,
    AdminUser(me): AdminUser,
    Body(req): Body<CreateVouchers>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let plan = db::plans::get(&state.db, &req.plan_id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such plan."))?;
    let count = req.count.unwrap_or(1);
    if !(1..=500).contains(&count) {
        return Err(ApiError::invalid("count", "1–500."));
    }
    let max_uses = req.max_uses.unwrap_or(1);
    if !(1..=100_000).contains(&max_uses) {
        return Err(ApiError::invalid("maxUses", "1–100000."));
    }
    if let Some(p) = req.period_days
        && !(p == 0 || (1..=3650).contains(&p))
    {
        return Err(ApiError::invalid(
            "periodDays",
            "0 (never expires) or 1–3650.",
        ));
    }
    if let Some(d) = req.expires_in_days
        && !(1..=3650).contains(&d)
    {
        return Err(ApiError::invalid("expiresInDays", "1–3650."));
    }
    let note = validate_note(req.note)?;
    let now = util::now_ms();
    let mut rows = Vec::with_capacity(count as usize);
    let mut tx = billing::begin(&state.db).await?;
    while rows.len() < count as usize {
        let v = VoucherRow {
            code: db::vouchers::new_code(),
            plan_id: Some(plan.id.clone()),
            plan_name: plan.name.clone(),
            period_days: req.period_days,
            max_uses,
            uses: 0,
            expires_at: req.expires_in_days.map(|d| now + d * DAY_MS),
            note: note.clone(),
            created_by: Some(me.user.id.clone()),
            created_at: now,
        };
        match db::vouchers::insert(&mut tx, &v).await {
            Ok(()) => rows.push(v),
            // 31^16 codes: a collision is astronomically rare; draw again.
            Err(e) if db::users::is_unique_violation(&e) => {}
            Err(e) => return Err(e.into()),
        }
    }
    tx.commit().await?;
    let vouchers: Vec<_> = rows.iter().map(VoucherRow::to_api).collect();
    Ok((StatusCode::CREATED, Json(json!({ "vouchers": vouchers }))))
}

async fn delete_voucher(
    State(state): State<AppState>,
    _: AdminUser,
    Path(code): Path<String>,
) -> ApiResult<StatusCode> {
    let not_found = || ApiError::not_found("No such code.");
    let code = db::vouchers::normalize_code(&code).ok_or_else(not_found)?;
    if db::vouchers::delete(&state.db, &code).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found())
    }
}

// ---- grants -----------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Grant {
    plan_id: Option<String>,
    /// Absent → the plan's period from now; `null` → never expires.
    #[serde(default, deserialize_with = "present")]
    expires_at: Option<Option<i64>>,
}

/// Tells an absent field (`None`) from an explicit `null` (`Some(None)`).
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(d).map(Some)
}

/// `POST /admin/users/{id}/subscription` (§7.5): sets the subscription exactly as given
/// and records a paid `admin` order; `planId: null` ends the subscription now.
async fn grant(
    State(state): State<AppState>,
    _: AdminUser,
    Path(id): Path<String>,
    Body(req): Body<Grant>,
) -> ApiResult<Json<Value>> {
    let user = db::users::get(&state.db, &id)
        .await?
        .filter(|u| !u.is_guest())
        .ok_or_else(|| ApiError::not_found("No such user."))?;
    let now = util::now_ms();
    match req.plan_id {
        None => {
            db::subscriptions::end(&state.db, &user.id, now).await?;
        }
        Some(plan_id) => {
            let plan = db::plans::get(&state.db, &plan_id)
                .await?
                .ok_or_else(|| ApiError::not_found("No such plan."))?;
            let expires_at = match req.expires_at {
                Some(e) => e,
                None => (plan.period_days > 0).then(|| now + plan.period_days * DAY_MS),
            };
            if expires_at.is_some_and(|e| e < 0) {
                return Err(ApiError::invalid("expiresAt", "epoch milliseconds."));
            }
            // The order records the period granted, in whole days (0 = never expires).
            let period_days = expires_at.map_or(0, |e| ((e - now).max(0) + DAY_MS - 1) / DAY_MS);
            let mut tx = billing::begin(&state.db).await?;
            db::orders::insert(
                &mut tx,
                &util::new_id(),
                &NewOrder {
                    user_id: &user.id,
                    plan_id: &plan.id,
                    plan_name: &plan.name,
                    amount_minor: 0,
                    currency: &plan.currency,
                    period_days,
                    provider: "admin",
                    reference: None,
                    paid_at: Some(now),
                },
                now,
            )
            .await?;
            db::subscriptions::put(&mut tx, &user.id, &plan, now, expires_at).await?;
            tx.commit().await?;
        }
    }
    Ok(Json(
        json!({ "user": admin_user_view(&state, &user).await? }),
    ))
}
