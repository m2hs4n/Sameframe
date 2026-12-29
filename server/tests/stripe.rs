//! Stripe Checkout (PRODUCTION §7.4) against a local stand-in for Stripe's API. Nothing here
//! contacts Stripe; the stand-in answers the way Stripe's documentation says it does.

mod common;

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode as AxStatus};
use axum::response::IntoResponse;
use common::{Client, TestApp};
use reqwest::header::SET_COOKIE;
use reqwest::{Method, StatusCode};
use sameframe_server::stripe;
use serde_json::{Value, json};

const KEY: &str = "sk_test_secretkey123";
const WHSEC: &str = "whsec_testsecret";
const PUBLIC: &str = "https://watch.example.com";

// ------------------------------------------------------------------ the stand-in

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Ok,
    Refuse,
}

#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    headers: HeaderMap,
    form: Vec<(String, String)>,
}

#[derive(Clone)]
struct FakeStripe {
    answer: Arc<Mutex<Answer>>,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl FakeStripe {
    fn set(&self, a: Answer) {
        *self.answer.lock().unwrap() = a;
    }
    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

async fn fake_handler(
    State(fake): State<FakeStripe>,
    method: axum::http::Method,
    uri: axum::http::Uri,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> axum::response::Response {
    let form: Vec<(String, String)> = url::form_urlencoded::parse(&body).into_owned().collect();
    let n = {
        let mut seen = fake.seen.lock().unwrap();
        seen.push(Seen {
            method: method.to_string(),
            path: uri.path().to_owned(),
            headers,
            form,
        });
        seen.len()
    };
    match *fake.answer.lock().unwrap() {
        Answer::Ok => {
            let id = format!("cs_test_{n}");
            axum::Json(json!({
                "id": id, "object": "checkout.session", "mode": "payment",
                "payment_status": "unpaid", "status": "open",
                "url": format!("https://checkout.stripe.test/c/pay/{id}"),
            }))
            .into_response()
        }
        Answer::Refuse => (
            AxStatus::BAD_REQUEST,
            axum::Json(json!({ "error": {
                "type": "invalid_request_error", "code": "amount_too_small",
                "message": "Internal detail that must not reach the buyer",
            }})),
        )
            .into_response(),
    }
}

async fn fake_stripe() -> (FakeStripe, String) {
    let fake = FakeStripe {
        answer: Arc::new(Mutex::new(Answer::Ok)),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    let app = Router::new()
        .fallback(fake_handler)
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (fake, format!("http://{addr}"))
}

/// An address where nothing listens.
async fn dead_address() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    format!("http://{addr}")
}

// ------------------------------------------------------------------------ helpers

async fn app_with(env: &[(&str, &str)], api_base: &str) -> TestApp {
    let mut all = vec![("SAMEFRAME_MODE", "production")];
    all.extend_from_slice(env);
    let base = api_base.to_owned();
    common::spawn_with_config(&all, move |c| c.stripe_api_base = base).await
}

/// Production, Stripe configured, public URL set, Stripe at `api_base`.
async fn stripe_app(api_base: &str) -> TestApp {
    app_with(
        &[
            ("SAMEFRAME_STRIPE_SECRET_KEY", KEY),
            ("SAMEFRAME_STRIPE_WEBHOOK_SECRET", WHSEC),
            ("SAMEFRAME_PUBLIC_URL", PUBLIC),
        ],
        api_base,
    )
    .await
}

/// The `Origin` the server accepts: the public URL when one is set.
fn origin_of(app: &TestApp) -> String {
    match &app.state.config.public_origin {
        Some(_) => PUBLIC.to_owned(),
        None => app.base.clone(),
    }
}

async fn signup(app: &TestApp, username: &str) -> Client {
    let mut c = app.client();
    let res = c
        .http
        .post(format!("{}/api/auth/signup", app.base))
        .header("origin", origin_of(app))
        .json(
            &json!({ "username": username, "email": format!("{username}@example.com"),
                       "password": "password-123" }),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let cookie = res.headers()[SET_COOKIE].to_str().unwrap();
    c.cookie = Some(cookie.split(';').next().unwrap().to_owned());
    c
}

/// A request as the client, with the `Origin` the server expects (`PUBLIC` when set).
async fn call(
    app: &TestApp,
    c: &Client,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = c
        .http
        .request(method, format!("{}{path}", app.base))
        .header("origin", origin_of(app));
    if let Some(cookie) = &c.cookie {
        req = req.header("cookie", cookie);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    let res = req.send().await.unwrap();
    let s = res.status();
    let text = res.text().await.unwrap();
    (
        s,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

async fn sign_in_admin(app: &TestApp) -> Client {
    let c = app.client();
    let res = c
        .http
        .post(format!("{}/api/auth/login", app.base))
        .header("origin", origin_of(app))
        .json(&json!({ "username": "admin", "password": common::ADMIN_PASSWORD }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let cookie = res.headers()[SET_COOKIE].to_str().unwrap();
    Client {
        cookie: Some(cookie.split(';').next().unwrap().to_owned()),
        ..c
    }
}

async fn plan(app: &TestApp, admin: &Client, name: &str, price: i64) -> String {
    let (s, v) = call(
        app,
        admin,
        Method::POST,
        "/api/admin/plans",
        Some(
            json!({ "name": name, "priceMinor": price, "currency": "usd", "periodDays": 30,
                     "storageMb": 1024, "maxViewers": 4, "maxRooms": 2 }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["plan"]["id"].as_str().unwrap().to_owned()
}

async fn order(app: &TestApp, c: &Client, body: Value) -> (StatusCode, Value) {
    call(app, c, Method::POST, "/api/billing/orders", Some(body)).await
}

async fn orders(app: &TestApp, c: &Client) -> Vec<Value> {
    let (s, v) = call(app, c, Method::GET, "/api/billing/orders", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["orders"].as_array().unwrap().clone()
}

async fn account(app: &TestApp, c: &Client) -> Value {
    let (s, v) = call(app, c, Method::GET, "/api/account", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn session_event(kind: &str, session: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "id": format!("evt_{}", now_secs()), "object": "event", "type": kind,
        "data": { "object": session },
    }))
    .unwrap()
}

fn completed(order_id: &str, session_id: &str, amount: i64, currency: &str) -> Vec<u8> {
    session_event(
        "checkout.session.completed",
        json!({ "id": session_id, "object": "checkout.session",
                "client_reference_id": order_id, "payment_status": "paid",
                "amount_total": amount, "currency": currency,
                "metadata": { "order_id": order_id } }),
    )
}

/// Posts a webhook the way Stripe does: no cookie, no `Origin`.
async fn webhook(app: &TestApp, body: &[u8], signature: Option<String>) -> (StatusCode, Value) {
    webhook_as(app, None, body, signature).await
}

async fn webhook_as(
    app: &TestApp,
    cookie: Option<&str>,
    body: &[u8],
    signature: Option<String>,
) -> (StatusCode, Value) {
    let mut req = reqwest::Client::new()
        .post(format!("{}/api/billing/stripe/webhook", app.base))
        .header("content-type", "application/json")
        .body(body.to_vec());
    if let Some(sig) = signature {
        req = req.header("stripe-signature", sig);
    }
    if let Some(c) = cookie {
        req = req.header("cookie", c);
    }
    let res = req.send().await.unwrap();
    let s = res.status();
    let text = res.text().await.unwrap();
    (
        s,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

fn signed(body: &[u8]) -> Option<String> {
    let t = now_secs();
    Some(format!("t={t},v1={}", stripe::sign(WHSEC, t, body)))
}

/// Starts a Stripe order for a fresh user: `(user, order id, session id)`.
async fn stripe_order(app: &TestApp, plan_id: &str, name: &str) -> (Client, String, String) {
    let user = signup(app, name).await;
    let (s, v) = order(app, &user, json!({ "planId": plan_id })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["order"]["id"].as_str().unwrap().to_owned();
    let session = v["order"]["reference"].as_str().unwrap().to_owned();
    (user, id, session)
}

fn field<'a>(seen: &'a Seen, k: &str) -> Option<&'a str> {
    seen.form
        .iter()
        .find(|(n, _)| n == k)
        .map(|(_, v)| v.as_str())
}

// -------------------------------------------------------------------------- tests

#[tokio::test]
async fn checkout_then_webhook_activates_the_plan_once() {
    let (fake, base) = fake_stripe().await;
    let app = stripe_app(&base).await;
    let admin = sign_in_admin(&app).await;
    let (s, v) = call(
        &app,
        &admin,
        Method::PATCH,
        "/api/admin/site",
        Some(json!({ "siteName": "Movie Club" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let pro = plan(&app, &admin, "Pro", 900).await;
    let user = signup(&app, "sam").await;

    let (s, v) = order(&app, &user, json!({ "planId": pro })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let o = &v["order"];
    assert_eq!(o["provider"], "stripe");
    assert_eq!(o["status"], "pending");
    assert_eq!(o["reference"], "cs_test_1");
    assert_eq!(
        v["checkoutUrl"],
        "https://checkout.stripe.test/c/pay/cs_test_1"
    );
    let order_id = o["id"].as_str().unwrap().to_owned();

    // What Stripe saw.
    let seen = fake.seen();
    assert_eq!(seen.len(), 1);
    let r = &seen[0];
    assert_eq!(r.method, "POST");
    assert_eq!(r.path, "/v1/checkout/sessions");
    assert_eq!(
        r.headers["authorization"].to_str().unwrap(),
        format!("Bearer {KEY}")
    );
    assert_eq!(
        r.headers["idempotency-key"].to_str().unwrap(),
        format!("sameframe-checkout-{order_id}")
    );
    assert_eq!(
        r.headers["content-type"].to_str().unwrap(),
        "application/x-www-form-urlencoded"
    );
    let expect = [
        ("mode", "payment".to_owned()),
        ("line_items[0][price_data][currency]", "usd".to_owned()),
        ("line_items[0][price_data][unit_amount]", "900".to_owned()),
        (
            "line_items[0][price_data][product_data][name]",
            "Movie Club — Pro".to_owned(),
        ),
        ("line_items[0][quantity]", "1".to_owned()),
        ("client_reference_id", order_id.clone()),
        ("metadata[order_id]", order_id.clone()),
        ("customer_email", "sam@example.com".to_owned()),
        ("success_url", format!("{PUBLIC}/billing?paid={order_id}")),
        (
            "cancel_url",
            format!("{PUBLIC}/billing?cancelled={order_id}"),
        ),
    ];
    for (k, want) in expect {
        assert_eq!(field(r, k), Some(want.as_str()), "{k}");
    }
    assert_eq!(r.form.len(), 10, "{:?}", r.form);

    // Not paid until the webhook says so.
    assert_eq!(account(&app, &user).await["subscription"], Value::Null);

    let body = completed(&order_id, "cs_test_1", 900, "usd");
    let (s, v) = webhook(&app, &body, signed(&body)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let list = orders(&app, &user).await;
    assert_eq!(list[0]["status"], "paid");
    assert!(list[0]["paidAt"].is_i64());
    let a = account(&app, &user).await;
    assert_eq!(a["subscription"]["planName"], "Pro");
    assert_eq!(a["subscription"]["active"], true);
    let expires = a["subscription"]["expiresAt"].clone();

    // A replay (Stripe retries, or someone resends it): nothing more happens.
    let (s, _) = webhook(&app, &body, signed(&body)).await;
    assert_eq!(s, StatusCode::OK);
    let async_ok = session_event(
        "checkout.session.async_payment_succeeded",
        json!({ "id": "cs_test_1", "client_reference_id": order_id, "payment_status": "paid",
                "amount_total": 900, "currency": "usd" }),
    );
    let (s, _) = webhook(&app, &async_ok, signed(&async_ok)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        account(&app, &user).await["subscription"]["expiresAt"],
        expires
    );
    assert_eq!(orders(&app, &user).await.len(), 1);
}

#[tokio::test]
async fn webhook_ignores_what_does_not_match_and_cancels_on_expiry() {
    let (_fake, base) = fake_stripe().await;
    let app = stripe_app(&base).await;
    let admin = sign_in_admin(&app).await;
    let pro = plan(&app, &admin, "Pro", 900).await;
    let (user, id, session) = stripe_order(&app, &pro, "sam").await;

    let cases = [
        completed(&id, &session, 899, "usd"),        // amount
        completed(&id, &session, 900, "eur"),        // currency
        completed(&id, "cs_test_other", 900, "usd"), // session
        completed("no-such-order", &session, 900, "usd"),
        session_event(
            // completed, but a delayed payment method has not cleared yet
            "checkout.session.completed",
            json!({ "id": session, "client_reference_id": id, "payment_status": "unpaid",
                    "amount_total": 900, "currency": "usd" }),
        ),
        session_event(
            // no client_reference_id
            "checkout.session.completed",
            json!({ "id": session, "payment_status": "paid",
                    "amount_total": 900, "currency": "usd" }),
        ),
        session_event("payment_intent.succeeded", json!({ "id": "pi_1" })),
        session_event("checkout.session.completed", json!({ "weird": true })),
    ];
    for body in &cases {
        let (s, v) = webhook(&app, body, signed(body)).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(orders(&app, &user).await[0]["status"], "pending");
    }
    assert_eq!(account(&app, &user).await["subscription"], Value::Null);

    // An expired session for another order of the same user changes nothing; this one's
    // cancels the order.
    let expired_other = session_event(
        "checkout.session.expired",
        json!({ "id": "cs_test_other", "client_reference_id": id, "payment_status": "unpaid" }),
    );
    let (s, _) = webhook(&app, &expired_other, signed(&expired_other)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(orders(&app, &user).await[0]["status"], "pending");
    let expired = session_event(
        "checkout.session.expired",
        json!({ "id": session, "client_reference_id": id, "payment_status": "unpaid" }),
    );
    let (s, _) = webhook(&app, &expired, signed(&expired)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(orders(&app, &user).await[0]["status"], "cancelled");

    // A failed delayed payment cancels too.
    let (user2, id2, session2) = stripe_order(&app, &pro, "eve").await;
    let failed = session_event(
        "checkout.session.async_payment_failed",
        json!({ "id": session2, "client_reference_id": id2, "payment_status": "unpaid" }),
    );
    let (s, _) = webhook(&app, &failed, signed(&failed)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(orders(&app, &user2).await[0]["status"], "cancelled");
}

#[tokio::test]
async fn a_late_payment_does_not_revive_a_cancelled_order() {
    let (_fake, base) = fake_stripe().await;
    let app = stripe_app(&base).await;
    let admin = sign_in_admin(&app).await;
    let pro = plan(&app, &admin, "Pro", 900).await;
    let (user, id, session) = stripe_order(&app, &pro, "sam").await;

    let (s, v) = call(
        &app,
        &user,
        Method::POST,
        &format!("/api/billing/orders/{id}/cancel"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["order"]["status"], "cancelled");

    let body = completed(&id, &session, 900, "usd");
    let (s, _) = webhook(&app, &body, signed(&body)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(orders(&app, &user).await[0]["status"], "cancelled");
    assert_eq!(account(&app, &user).await["subscription"], Value::Null);
}

#[tokio::test]
async fn signatures_are_checked_over_http() {
    let (_fake, base) = fake_stripe().await;
    let app = stripe_app(&base).await;
    let admin = sign_in_admin(&app).await;
    let pro = plan(&app, &admin, "Pro", 900).await;
    let (user, id, session) = stripe_order(&app, &pro, "sam").await;
    let body = completed(&id, &session, 900, "usd");
    let t = now_secs();

    let bad = [
        None,
        Some(String::new()),
        Some(format!(
            "t={t},v1={}",
            stripe::sign("whsec_wrong", t, &body)
        )),
        Some(format!(
            "t={},v1={}",
            t - 400,
            stripe::sign(WHSEC, t - 400, &body)
        )),
        Some(format!("t={t},v0={}", stripe::sign(WHSEC, t, &body))),
        Some("nonsense".to_owned()),
    ];
    for sig in bad {
        let (s, v) = webhook(&app, &body, sig.clone()).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{sig:?}: {v}");
    }
    // Signed, then altered.
    let sig = signed(&body);
    let altered = completed(&id, &session, 1, "usd");
    let (s, _) = webhook(&app, &altered, sig).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // A signed body that is not an event.
    let (s, _) = webhook(&app, b"[1,2]", signed(b"[1,2]")).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(orders(&app, &user).await[0]["status"], "pending");

    // Several v1 entries (a rolled secret): one valid is enough.
    let header = format!(
        "t={t},v1={},v1={}",
        stripe::sign("whsec_old", t, &body),
        stripe::sign(WHSEC, t, &body)
    );
    let (s, _) = webhook(&app, &body, Some(header)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(orders(&app, &user).await[0]["status"], "paid");

    // The body cap.
    let big = vec![b' '; stripe::WEBHOOK_BODY_MAX + 1];
    let (s, _) = webhook(&app, &big, signed(&big)).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn a_guest_session_gains_nothing_at_the_webhook() {
    let (_fake, base) = fake_stripe().await;
    let app = stripe_app(&base).await;
    let admin = sign_in_admin(&app).await;
    let pro = plan(&app, &admin, "Pro", 900).await;
    let (user, id, session) = stripe_order(&app, &pro, "sam").await;

    // A guest, through a room's public link.
    let (s, v) = call(
        &app,
        &admin,
        Method::POST,
        "/api/rooms",
        Some(json!({ "name": "Night" })),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let room = v["room"]["id"].as_str().unwrap().to_owned();
    let (s, v) = call(
        &app,
        &admin,
        Method::PATCH,
        &format!("/api/rooms/{room}"),
        Some(json!({ "settings": { "guestAccess": true } })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let token = v["room"]["guestLink"]
        .as_str()
        .unwrap()
        .trim_start_matches("/g/")
        .to_owned();
    let res = reqwest::Client::new()
        .post(format!("{}/api/guest/{token}", app.base))
        .header("origin", PUBLIC)
        .json(&json!({ "displayName": "Gus" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let cookie = res.headers()[SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();

    // Unsigned or badly signed: the same 400 as anyone gets; the session changes nothing.
    let body = completed(&id, &session, 900, "usd");
    let (anon, _) = webhook_as(&app, None, &body, None).await;
    let (as_guest, _) = webhook_as(&app, Some(&cookie), &body, None).await;
    assert_eq!(anon, StatusCode::BAD_REQUEST);
    assert_eq!(as_guest, StatusCode::BAD_REQUEST);
    let wrong = Some(format!(
        "t={},v1={}",
        now_secs(),
        stripe::sign("whsec_guess", now_secs(), &body)
    ));
    let (s, _) = webhook_as(&app, Some(&cookie), &body, wrong).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(orders(&app, &user).await[0]["status"], "pending");
}

#[tokio::test]
async fn provider_selection() {
    let (fake, base) = fake_stripe().await;

    // Stripe configured, manual payments on (the default).
    let app = stripe_app(&base).await;
    let admin = sign_in_admin(&app).await;
    // The admin checklist's first line.
    let (_, stats) = call(&app, &admin, Method::GET, "/api/admin/stats", None).await;
    assert_eq!(stats["publicUrl"], true);
    let pro = plan(&app, &admin, "Pro", 900).await;
    let free = plan(&app, &admin, "Free", 0).await;
    let user = signup(&app, "sam").await;
    let (s, v) = call(&app, &user, Method::GET, "/api/site", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["payments"], json!({ "manual": true, "stripe": true }));

    let (s, v) = order(&app, &user, json!({ "planId": free })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["order"]["provider"], "free");
    assert!(v.get("checkoutUrl").is_none());

    let (s, v) = order(&app, &user, json!({ "planId": pro, "provider": "manual" })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["order"]["provider"], "manual");
    assert!(v.get("checkoutUrl").is_none());
    let manual_id = v["order"]["id"].as_str().unwrap().to_owned();

    // One pending order per user across providers: Stripe replaces the manual one.
    let (s, v) = order(&app, &user, json!({ "planId": pro, "provider": "stripe" })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["order"]["provider"], "stripe");
    assert!(v["checkoutUrl"].is_string());
    let stripe_id = v["order"]["id"].as_str().unwrap().to_owned();
    let list = orders(&app, &user).await;
    let status = |id: &str| {
        list.iter().find(|o| o["id"] == id).unwrap()["status"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(status(&manual_id), "cancelled");
    assert_eq!(status(&stripe_id), "pending");
    // … and the default is Stripe.
    let (_, v) = order(&app, &user, json!({ "planId": pro })).await;
    assert_eq!(v["order"]["provider"], "stripe");
    let (s, _) = order(&app, &user, json!({ "planId": pro, "provider": "paypal" })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // A reference is for transfers only.
    let sid = v["order"]["id"].as_str().unwrap();
    let (s, _) = call(
        &app,
        &user,
        Method::PATCH,
        &format!("/api/billing/orders/{sid}"),
        Some(json!({ "reference": "x" })),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Manual payments off: explicit manual is refused, Stripe still works.
    let (s, _) = call(
        &app,
        &admin,
        Method::PATCH,
        "/api/admin/site",
        Some(json!({ "manualPayments": false })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = order(&app, &user, json!({ "planId": pro, "provider": "manual" })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, v) = order(&app, &user, json!({ "planId": pro })).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["order"]["provider"], "stripe");
    let before = fake.seen().len();

    // Stripe not configured: default manual; explicit Stripe refused; nothing sent.
    let plain = app_with(&[], &base).await;
    let padmin = sign_in_admin(&plain).await;
    let ppro = plan(&plain, &padmin, "Pro", 900).await;
    let puser = signup(&plain, "sam").await;
    let (s, v) = order(&plain, &puser, json!({ "planId": ppro })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["order"]["provider"], "manual");
    let (s, _) = order(
        &plain,
        &puser,
        json!({ "planId": ppro, "provider": "stripe" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // Neither available.
    let (s, _) = call(
        &plain,
        &padmin,
        Method::PATCH,
        "/api/admin/site",
        Some(json!({ "manualPayments": false })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = order(&plain, &puser, json!({ "planId": ppro })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // The webhook does not exist without Stripe.
    let body = b"{}";
    let (s, _) = webhook(&plain, body, signed(body)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Stripe variables set but no public URL: Stripe is not active (PRODUCTION §7.4). `/site`
    // says so, the default falls back to manual, an explicit Stripe order is refused like
    // any unavailable provider; the webhook still settles orders already at Stripe.
    let nourl = app_with(
        &[
            ("SAMEFRAME_STRIPE_SECRET_KEY", KEY),
            ("SAMEFRAME_STRIPE_WEBHOOK_SECRET", WHSEC),
        ],
        &base,
    )
    .await;
    assert!(!nourl.state.config.stripe_enabled());
    let nadmin = sign_in_admin(&nourl).await;
    let npro = plan(&nourl, &nadmin, "Pro", 900).await;
    let nuser = signup(&nourl, "sam").await;
    let (s, v) = call(&nourl, &nuser, Method::GET, "/api/site", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["payments"], json!({ "manual": true, "stripe": false }));
    let (s, v) = order(&nourl, &nuser, json!({ "planId": npro })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["order"]["provider"], "manual");
    assert!(v.get("checkoutUrl").is_none());
    let (s, v) = order(
        &nourl,
        &nuser,
        json!({ "planId": npro, "provider": "stripe" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    assert_eq!(
        v["error"]["message"],
        "This payment method is not available."
    );
    let (s, _) = webhook(&nourl, body, signed(body)).await;
    assert_ne!(s, StatusCode::NOT_FOUND);
    assert_eq!(fake.seen().len(), before);

    // Private mode: no webhook either.
    let private = common::spawn_with_env(&[
        ("SAMEFRAME_STRIPE_SECRET_KEY", KEY),
        ("SAMEFRAME_STRIPE_WEBHOOK_SECRET", WHSEC),
    ])
    .await;
    let (s, _) = webhook(&private, body, signed(body)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn stripe_down_or_refusing_cancels_the_order_cleanly() {
    const MESSAGE: &str = "The payment provider did not answer. Try again.";

    // Nothing listening.
    let app = stripe_app(&dead_address().await).await;
    let admin = sign_in_admin(&app).await;
    let pro = plan(&app, &admin, "Pro", 900).await;
    let user = signup(&app, "sam").await;
    let (s, v) = order(&app, &user, json!({ "planId": pro })).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    assert_eq!(v["error"]["message"], MESSAGE);
    assert!(!v.to_string().contains(KEY));
    let list = orders(&app, &user).await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["status"], "cancelled");
    assert_eq!(list[0]["provider"], "stripe");

    // Stripe answers with an error.
    let (fake, base) = fake_stripe().await;
    fake.set(Answer::Refuse);
    let app = stripe_app(&base).await;
    let admin = sign_in_admin(&app).await;
    let pro = plan(&app, &admin, "Pro", 900).await;
    let user = signup(&app, "sam").await;
    let (s, v) = order(&app, &user, json!({ "planId": pro })).await;
    assert_eq!(s, StatusCode::BAD_GATEWAY, "{v}");
    assert_eq!(v["error"]["message"], MESSAGE);
    let text = v.to_string();
    assert!(!text.contains("Internal detail"), "{text}");
    assert!(!text.contains("amount_too_small"), "{text}");
    assert!(!text.contains(KEY));
    let list = orders(&app, &user).await;
    assert_eq!(list[0]["status"], "cancelled");
    assert_eq!(fake.seen().len(), 1);

    // It comes back: the next order goes through.
    fake.set(Answer::Ok);
    let (s, v) = order(&app, &user, json!({ "planId": pro })).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert!(v["checkoutUrl"].is_string());
}

#[tokio::test]
async fn webhook_needs_no_cookie_and_no_origin() {
    let (_fake, base) = fake_stripe().await;
    let app = stripe_app(&base).await;
    let admin = sign_in_admin(&app).await;
    let pro = plan(&app, &admin, "Pro", 900).await;
    let (user, id, session) = stripe_order(&app, &pro, "sam").await;
    let body = completed(&id, &session, 900, "usd");
    // `webhook` sends neither; a foreign Origin does not matter either.
    let res = reqwest::Client::new()
        .post(format!("{}/api/billing/stripe/webhook", app.base))
        .header("origin", "https://evil.example")
        .header("stripe-signature", signed(&body).unwrap())
        .body(body.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(orders(&app, &user).await[0]["status"], "paid");
    // Everything else still needs the right Origin.
    let res = reqwest::Client::new()
        .post(format!("{}/api/billing/orders", app.base))
        .header("cookie", user.cookie.clone().unwrap())
        .json(&json!({ "planId": pro }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}
