//! Production edition, part 1 (PRODUCTION.md): mode, sign-up, site settings, plans, orders,
//! vouchers, entitlements, account, admin additions, migration 0005.

mod common;

use std::borrow::Cow;
use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{Client, TestApp};
use reqwest::header::SET_COOKIE;
use reqwest::{Method, StatusCode};
use sameframe_server::config::{Config, Mode};
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

async fn production() -> TestApp {
    common::spawn_with_env(&[("SAMEFRAME_MODE", "production")]).await
}

/// `POST /auth/signup`; on success the client carries the new session.
async fn try_signup(c: &mut Client, body: Value) -> (StatusCode, Value) {
    let (s, v, h) = c.send(Method::POST, "/api/auth/signup", Some(body)).await;
    if let Some(cookie) = h.get(SET_COOKIE) {
        c.cookie = Some(
            cookie
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .to_owned(),
        );
    }
    (s, v)
}

async fn signup(app: &TestApp, username: &str) -> Client {
    let mut c = app.client();
    let (s, v) = try_signup(
        &mut c,
        json!({ "username": username, "email": format!("{username}@example.com"),
                "password": "password-123" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    c
}

fn plan_body(name: &str, price: i64, period: i64) -> Value {
    json!({ "name": name, "priceMinor": price, "currency": "usd", "periodDays": period,
            "storageMb": 2048, "maxViewers": 4, "maxRooms": 2, "downloads": true })
}

async fn create_plan(admin: &Client, body: Value) -> Value {
    let (s, v) = admin.post("/api/admin/plans", body).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["plan"].clone()
}

async fn me(c: &Client) -> Value {
    let (s, v) = c.get("/api/auth/me").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["user"].clone()
}

async fn account(c: &Client) -> Value {
    let (s, v) = c.get("/api/account").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v
}

fn caps(u: &Value) -> [bool; 4] {
    [
        u["canCreateRooms"].as_bool().unwrap(),
        u["canUpload"].as_bool().unwrap(),
        u["canDownload"].as_bool().unwrap(),
        u["canManageLibrary"].as_bool().unwrap(),
    ]
}

/// Opens the running server's database (WAL: safe next to the server's pool).
async fn open_db(app: &TestApp) -> sqlx::SqlitePool {
    let opts = SqliteConnectOptions::from_str("sqlite://")
        .unwrap()
        .filename(app.data.join("sameframe.db"))
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap()
}

#[test]
fn mode_parsing() {
    let cfg = |mode: Option<&str>| {
        Config::from_lookup(|k| match k {
            "SAMEFRAME_MODE" => mode.map(str::to_owned),
            _ => None,
        })
    };
    assert_eq!(cfg(None).unwrap().mode, Mode::Production);
    assert_eq!(cfg(Some("private")).unwrap().mode, Mode::Private);
    assert_eq!(cfg(Some("PRODUCTION")).unwrap().mode, Mode::Production);
    assert!(cfg(Some("saas")).is_err());
    assert_eq!(cfg(Some("production")).unwrap().password_min_length, 8);
    assert_eq!(cfg(None).unwrap().password_min_length, 8);
    assert_eq!(cfg(Some("private")).unwrap().password_min_length, 1);
}

#[tokio::test]
async fn private_mode_keeps_billing_out() {
    let app = common::spawn().await;
    let admin = app.admin().await;
    let anon = app.client();
    let (s, v) = anon.get("/api/meta").await;
    assert_eq!((s, v["mode"].as_str()), (StatusCode::OK, Some("private")));
    assert_eq!(v["edition"], "production");

    // Production-only endpoints do not exist, for anyone.
    for c in [&anon, &admin] {
        for (m, path) in [
            (Method::POST, "/api/auth/signup"),
            (Method::GET, "/api/billing/orders"),
            (Method::POST, "/api/billing/orders"),
            (Method::POST, "/api/billing/redeem"),
            (Method::GET, "/api/billing/orders/x"),
            (Method::PATCH, "/api/billing/orders/x"),
            (Method::POST, "/api/billing/orders/x/cancel"),
            (Method::GET, "/api/admin/plans"),
            (Method::POST, "/api/admin/plans"),
            (Method::GET, "/api/admin/orders"),
            (Method::POST, "/api/admin/orders/x/paid"),
            (Method::GET, "/api/admin/vouchers"),
            (Method::POST, "/api/admin/vouchers"),
            (Method::POST, "/api/admin/users/x/subscription"),
        ] {
            let (s, _, _) = c.send(m.clone(), path, Some(json!({}))).await;
            assert_eq!(s, StatusCode::NOT_FOUND, "{m} {path}");
        }
    }

    // `/account`, `/site` and `/admin/site` exist in both modes. The payment text stays
    // out of the account in private mode even when one is stored.
    let (s, _) = admin
        .patch(
            "/api/admin/site",
            json!({ "paymentInstructions": "Bank 1234" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (user, _) = app.user(&admin, "sam", json!({ "canUpload": true })).await;
    let a = account(&user).await;
    assert_eq!(a["subscription"], Value::Null);
    assert_eq!(a["limits"], Value::Null);
    assert_eq!(a["usage"]["rooms"], 0);
    assert_eq!(a["paymentInstructions"], "");
    let u = me(&user).await;
    // Private mode: the stored flags, as before.
    assert_eq!(caps(&u), [true, true, false, false]);
    assert_eq!(u["guest"], false);
    assert!(u.get("email").is_some());
    user.create_room("Mine").await;
    assert_eq!(account(&user).await["usage"]["rooms"], 1);

    let (s, site) = anon.get("/api/site").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(site["mode"], "private");
    assert_eq!(site["edition"], "production");
    assert_eq!(site["guestLinks"], false);
    assert_eq!(site["signupOpen"], false);
    assert_eq!(site["plans"], json!([]));
    assert_eq!(
        site["payments"],
        json!({ "manual": false, "stripe": false })
    );
    let (s, _) = admin
        .patch(
            "/api/admin/site",
            json!({ "siteName": "Den", "guestLinks": true }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (_, site) = anon.get("/api/site").await;
    assert_eq!(site["siteName"], "Den");
    assert_eq!(site["guestLinks"], true);

    let (s, stats) = admin.get("/api/admin/stats").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(stats["mode"], "private");
    assert_eq!(stats["publicUrl"], false);
    assert_eq!(stats["subscribers"], 0);
    assert_eq!(stats["guests"], 0);
    assert_eq!(stats["revenue"], json!([]));
}

#[tokio::test]
async fn signup_rules_and_login_by_email() {
    let app = production().await;
    let admin = app.admin().await;
    let (s, v) = app.client().get("/api/meta").await;
    assert_eq!(
        (s, v["mode"].as_str()),
        (StatusCode::OK, Some("production"))
    );
    assert_eq!(v["edition"], "production");
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(v["passwordMinLength"], 8);

    let mut c = app.client();
    for (body, field) in [
        (
            json!({ "username": "a b", "email": "a@b.co", "password": "password-1" }),
            "Username",
        ),
        (
            json!({ "username": "anna", "email": "not-mail", "password": "password-1" }),
            "e-mail",
        ),
        (
            json!({ "username": "anna", "email": "a@b.co", "password": "short" }),
            "8",
        ),
    ] {
        let (s, v) = try_signup(&mut c, body).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
        assert!(
            v["error"]["message"].as_str().unwrap().contains(field),
            "{v}"
        );
    }
    let (s, v) = try_signup(
        &mut c,
        json!({ "username": "anna", "email": "Anna@Example.com", "password": "password-123",
                "displayName": "Anna K" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let u = &v["user"];
    assert_eq!(u["email"], "Anna@Example.com");
    assert_eq!(u["displayName"], "Anna K");
    assert_eq!(u["guest"], false);
    assert_eq!(u.get("guestRoomId"), Some(&Value::Null));
    assert_eq!(caps(u), [false; 4]);
    assert_eq!(me(&c).await["username"], "anna");

    // Taken: the message and `field` say which.
    let (s, v) = try_signup(
        &mut app.client(),
        json!({ "username": "ANNA", "email": "x@example.com", "password": "password-123" }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert!(
        v["error"]["message"].as_str().unwrap().contains("username"),
        "{v}"
    );
    assert_eq!(v["error"]["code"], "conflict");
    assert_eq!(v["error"]["field"], "username");
    let (s, v) = try_signup(
        &mut app.client(),
        json!({ "username": "other", "email": "anna@EXAMPLE.com", "password": "password-123" }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert!(
        v["error"]["message"].as_str().unwrap().contains("e-mail"),
        "{v}"
    );
    assert_eq!(v["error"]["code"], "conflict");
    assert_eq!(v["error"]["field"], "email");

    // Sign in with the address, in any case; the username still works.
    let mut by_mail = app.client();
    by_mail.login("anna@example.COM", "password-123").await;
    assert_eq!(me(&by_mail).await["username"], "anna");
    let (s, _) = app
        .client()
        .try_login("anna@example.com", "wrong-password")
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    app.client().login("anna", "password-123").await;

    // Admins create accounts with an address too; e-mails are unique across both paths.
    let (s, v) = admin
        .post(
            "/api/admin/users",
            json!({ "username": "bob", "password": "password-123", "email": "ANNA@example.com" }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["field"], "email");
    let (s, v) = admin
        .post(
            "/api/admin/users",
            json!({ "username": "bob", "password": "password-123", "email": "bo@example.com" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["user"]["email"], "bo@example.com");
    let bob = format!("/api/admin/users/{}", v["user"]["id"].as_str().unwrap());
    let (s, v) = admin
        .post(
            "/api/admin/users",
            json!({ "username": "BOB", "password": "password-123", "email": "b2@example.com" }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["field"], "username");
    // Changing to a taken address, by an admin or by the user.
    let (s, v) = admin
        .patch(&bob, json!({ "email": "anna@example.com" }))
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["field"], "email");
    let (s, v) = c
        .patch(
            "/api/auth/me",
            json!({ "email": "BO@example.com", "password": "password-123" }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["field"], "email");

    // Closed sign-up.
    let (s, _) = admin
        .patch("/api/admin/site", json!({ "signupOpen": false }))
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(app.client().get("/api/site").await.1["signupOpen"], false);
    let (s, v) = try_signup(
        &mut app.client(),
        json!({ "username": "cara", "email": "c@example.com", "password": "password-123" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(v["error"]["code"], "signup_closed");
    // Errors that are not about one field have no such key.
    assert!(v["error"].get("field").is_none(), "{v}");
}

#[tokio::test]
async fn signup_rate_limit() {
    let app = production().await;
    // Five attempts that reach the database per IP and hour (the two conflicts count);
    // malformed requests do not.
    for i in 0..3 {
        signup(&app, &format!("user{i}")).await;
    }
    let mut c = app.client();
    for _ in 0..3 {
        let (s, _) = try_signup(
            &mut c,
            json!({ "username": "x", "email": "bad", "password": "password-123" }),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }
    for _ in 0..2 {
        let (s, _) = try_signup(
            &mut c,
            json!({ "username": "user0", "email": "new@example.com", "password": "password-123" }),
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT);
    }
    let (s, v) = try_signup(
        &mut c,
        json!({ "username": "late", "email": "late@example.com", "password": "password-123" }),
    )
    .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{v}");
}

#[tokio::test]
async fn plans_crud_and_validation() {
    let app = production().await;
    let admin = app.admin().await;
    let anon = app.client();

    // Required fields and ranges; every error names its field.
    for (patch, field) in [
        (json!({ "name": "" }), "name"),
        (json!({ "name": "x".repeat(41) }), "name"),
        (json!({ "description": "x".repeat(201) }), "description"),
        (json!({ "perks": vec!["p"; 9] }), "perks"),
        (json!({ "perks": [""] }), "perks"),
        (json!({ "priceMinor": -1 }), "priceMinor"),
        (json!({ "currency": "dollars" }), "currency"),
        (json!({ "periodDays": 3651 }), "periodDays"),
        (json!({ "storageMb": 10_000_001 }), "storageMb"),
        (json!({ "maxViewers": 0 }), "maxViewers"),
        (json!({ "maxViewers": 501 }), "maxViewers"),
        (json!({ "maxRooms": 101 }), "maxRooms"),
    ] {
        let mut body = plan_body("Basic", 500, 30);
        body.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        let (s, v) = admin.post("/api/admin/plans", body).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{patch}: {v}");
        assert!(
            v["error"]["message"].as_str().unwrap().contains(field),
            "{v}"
        );
        assert_eq!(v["error"]["field"], field, "{v}");
    }
    let (s, v) = admin
        .post("/api/admin/plans", json!({ "name": "No price" }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("priceMinor")
    );
    assert_eq!(v["error"]["field"], "priceMinor");
    let (user, _) = app.user(&admin, "sam", json!({})).await;
    let (s, _) = user.post("/api/admin/plans", plan_body("X", 0, 0)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let mut body = plan_body("Pro", 900, 30);
    body["perks"] = json!(["  Priority support "]);
    body["highlight"] = json!(true);
    body["sort"] = json!(2);
    let pro = create_plan(&admin, body).await;
    assert_eq!(pro["currency"], "USD");
    assert_eq!(pro["perks"], json!(["Priority support"]));
    assert_eq!(pro["subscribers"], 0);
    assert_eq!(pro["visible"], true);
    assert_eq!(pro["calls"], false);
    let basic = create_plan(&admin, plan_body("Basic", 500, 30)).await;
    let mut hidden = plan_body("Staff", 0, 0);
    hidden["visible"] = json!(false);
    let staff = create_plan(&admin, hidden).await;

    // Highlight is exclusive.
    let (s, v) = admin
        .patch(
            &format!("/api/admin/plans/{}", basic["id"].as_str().unwrap()),
            json!({ "highlight": true, "description": "For two" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["plan"]["highlight"], true);
    assert_eq!(v["plan"]["name"], "Basic");
    assert_eq!(v["plan"]["createdAt"], basic["createdAt"]);
    let (_, list) = admin.get("/api/admin/plans").await;
    let plans = list["plans"].as_array().unwrap();
    assert_eq!(plans.len(), 3);
    let highlighted: Vec<_> = plans.iter().filter(|p| p["highlight"] == true).collect();
    assert_eq!(highlighted.len(), 1);
    assert_eq!(highlighted[0]["id"], basic["id"]);
    let (s, _) = admin
        .patch("/api/admin/plans/nope", json!({ "name": "x" }))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = admin
        .patch(
            &format!("/api/admin/plans/{}", basic["id"].as_str().unwrap()),
            json!({ "maxRooms": 0 }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // `/site` lists the visible plans by sort, then price, without admin fields.
    let (_, site) = anon.get("/api/site").await;
    let names: Vec<_> = site["plans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Basic", "Pro"]);
    assert!(site["plans"][0].get("subscribers").is_none());

    // A hidden plan cannot be bought; it can be granted.
    let staff_id = staff["id"].as_str().unwrap();
    let (s, _) = user
        .post("/api/billing/orders", json!({ "planId": staff_id }))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let uid = me(&user).await["id"].as_str().unwrap().to_owned();
    let (s, v) = admin
        .post(
            &format!("/api/admin/users/{uid}/subscription"),
            json!({ "planId": staff_id }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // Delete: refused while somebody has it, allowed afterwards; orders keep the name.
    let (s, v) = admin.delete(&format!("/api/admin/plans/{staff_id}")).await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    let (_, list) = admin.get("/api/admin/plans").await;
    let s_row = list["plans"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == staff_id)
        .unwrap()
        .clone();
    assert_eq!(s_row["subscribers"], 1);
    let (s, _) = admin
        .post(
            &format!("/api/admin/users/{uid}/subscription"),
            json!({ "planId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = admin.delete(&format!("/api/admin/plans/{staff_id}")).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = admin.delete(&format!("/api/admin/plans/{staff_id}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, orders) = admin.get("/api/admin/orders").await;
    let o = &orders["orders"][0];
    assert_eq!(
        (o["planName"].as_str(), &o["planId"]),
        (Some("Staff"), &Value::Null)
    );
    // The ended subscription stays, without its plan.
    let a = account(&user).await;
    assert_eq!(a["subscription"]["planId"], Value::Null);
    assert_eq!(a["subscription"]["active"], false);
}

#[tokio::test]
async fn free_plan_and_derived_capabilities() {
    let app = production().await;
    let admin = app.admin().await;
    let user = signup(&app, "sam").await;

    // No plan: everything off, and the API refuses accordingly.
    let u = me(&user).await;
    assert_eq!(caps(&u), [false; 4]);
    let a = account(&user).await;
    assert_eq!(a["email"], "sam@example.com");
    assert_eq!(a["subscription"], Value::Null);
    assert_eq!(
        a["limits"],
        json!({ "storageBytes": 0, "maxViewers": 0, "maxRooms": 0, "downloads": false,
                "calls": false, "publicLinks": false })
    );
    let (s, _) = user.post("/api/rooms", json!({ "name": "R" })).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    let (s, _) = user
        .post("/api/uploads", json!({ "name": "a.mp4", "size": 10 }))
        .await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    let (s, _) = user
        .post(
            "/api/downloads",
            json!({ "url": "https://example.com/a.mp4" }),
        )
        .await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);

    let mut free = plan_body("Free", 0, 0);
    free["storageMb"] = json!(0);
    free["downloads"] = json!(true);
    let free = create_plan(&admin, free).await;
    let fid = free["id"].as_str().unwrap();
    let (s, v) = user
        .post("/api/billing/orders", json!({ "planId": fid }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let o = &v["order"];
    assert_eq!(o["status"], "paid");
    assert_eq!(o["provider"], "free");
    assert_eq!(o["amountMinor"], 0);
    assert!(o["paidAt"].is_i64());
    assert!(o.get("user").is_none());
    assert_eq!(o["note"], Value::Null);
    let a = account(&user).await;
    assert_eq!(a["subscription"]["active"], true);
    assert_eq!(a["subscription"]["expiresAt"], Value::Null);
    assert_eq!(a["limits"]["maxRooms"], 2);
    // Streaming only: rooms yes, library no, downloads no (they need storage).
    assert_eq!(caps(&me(&user).await), [true, false, false, false]);
    let room = user.create_room("Mine").await;
    assert_eq!(account(&user).await["usage"]["rooms"], 1);
    let (s, _) = user
        .post("/api/uploads", json!({ "name": "a.mp4", "size": 10 }))
        .await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    // The `guest` field travels in WebSocket payloads.
    let (_ws, hello) = user.ws(&room).await;
    assert!(hello.to_string().contains("\"guest\":false"), "{hello}");

    // A free plan cannot be taken again while it is active.
    let (s, _) = user
        .post("/api/billing/orders", json!({ "planId": fid }))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // A plan with storage and downloads.
    let full = create_plan(&admin, plan_body("Full", 0, 30)).await;
    let (s, _) = user
        .post("/api/billing/orders", json!({ "planId": full["id"] }))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(caps(&me(&user).await), [true, true, true, false]);
    let (s, v) = user
        .post("/api/uploads", json!({ "name": "a.mp4", "size": 10 }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(account(&user).await["usage"]["storageBytes"], 10);

    // Expired (an admin grant ending in the past): back to nothing.
    let uid = me(&user).await["id"].as_str().unwrap().to_owned();
    let (s, v) = admin
        .post(
            &format!("/api/admin/users/{uid}/subscription"),
            json!({ "planId": full["id"], "expiresAt": now_ms() - 1000 }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["subscription"]["active"], false);
    assert_eq!(caps(&v["user"]), [false; 4]);
    assert_eq!(caps(&me(&user).await), [false; 4]);
    let (s, _) = user.post("/api/rooms", json!({ "name": "R2" })).await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    let a = account(&user).await;
    assert_eq!(a["subscription"]["planName"], "Full");
    assert_eq!(a["limits"]["maxRooms"], 0);

    // Admins are never limited.
    assert_eq!(caps(&me(&admin).await), [true; 4]);
    assert_eq!(account(&admin).await["limits"], Value::Null);
}

#[tokio::test]
async fn manual_order_lifecycle() {
    let app = production().await;
    let admin = app.admin().await;
    let user = signup(&app, "sam").await;
    let other = signup(&app, "eve").await;
    let pro = create_plan(&admin, plan_body("Pro", 900, 30)).await;
    let basic = create_plan(&admin, plan_body("Basic", 500, 30)).await;

    let (s, v) = user
        .post(
            "/api/billing/orders",
            json!({ "planId": pro["id"], "provider": "stripe" }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    let (s, _) = user
        .post("/api/billing/orders", json!({ "planId": "nope" }))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, v) = user
        .post("/api/billing/orders", json!({ "planId": pro["id"] }))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let first = v["order"].clone();
    assert_eq!(first["status"], "pending");
    assert_eq!(first["provider"], "manual");
    assert_eq!(first["amountMinor"], 900);
    assert_eq!(first["currency"], "USD");
    let first_id = first["id"].as_str().unwrap();

    // A second pending order cancels the first.
    let (_, v) = user
        .post("/api/billing/orders", json!({ "planId": basic["id"] }))
        .await;
    let second_id = v["order"]["id"].as_str().unwrap().to_owned();
    let (_, list) = user.get("/api/billing/orders").await;
    let orders = list["orders"].as_array().unwrap();
    assert_eq!(orders.len(), 2);
    assert_eq!(orders[0]["id"], second_id.as_str());
    assert_eq!(orders[1]["status"], "cancelled");
    let (s, _) = user
        .patch(
            &format!("/api/billing/orders/{first_id}"),
            json!({ "reference": "x" }),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // The buyer reads one order; nobody else can, not even an admin on this path.
    let path = format!("/api/billing/orders/{second_id}");
    let (s, v) = user.get(&path).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["order"], orders[0]);
    for (c, p) in [
        (&other, path.as_str()),
        (&admin, path.as_str()),
        (&user, "/api/billing/orders/nope"),
    ] {
        let (s, _) = c.get(p).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{p}");
    }
    let (s, _) = app.client().get(&path).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // The buyer attaches a reference; nobody else can touch the order.
    let (s, _) = other.patch(&path, json!({ "reference": "mine" })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = user
        .patch(&path, json!({ "reference": "x".repeat(201) }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, v) = user.patch(&path, json!({ "reference": " TX-4711 " })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["order"]["reference"], "TX-4711");

    // Admin view: filter, search, buyer data.
    let (_, v) = admin.get("/api/admin/orders?status=pending").await;
    assert_eq!(v["orders"].as_array().unwrap().len(), 1);
    let o = &v["orders"][0];
    assert_eq!(o["user"]["username"], "sam");
    assert_eq!(o["user"]["email"], "sam@example.com");
    assert_eq!(o["user"]["guest"], false);
    // The username / e-mail match both of sam's orders; reference and id only one.
    for (q, n) in [
        ("tx-47", 1),
        ("SAM@", 2),
        ("sam", 2),
        (second_id.as_str(), 1),
    ] {
        let (_, v) = admin.get(&format!("/api/admin/orders?q={q}")).await;
        assert_eq!(v["orders"].as_array().unwrap().len(), n, "{q}");
    }
    let (_, v) = admin.get("/api/admin/orders?q=nobody").await;
    assert_eq!(v["orders"], json!([]));
    let (s, _) = admin.get("/api/admin/orders?status=weird").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, stats) = admin.get("/api/admin/stats").await;
    assert_eq!(stats["pendingOrders"], 1);
    assert_eq!(stats["mode"], "production");

    // Paid by the admin → subscription; paying again changes nothing.
    let paid_path = format!("/api/admin/orders/{second_id}/paid");
    let (s, v) = admin.post(&paid_path, json!({ "note": "bank 12" })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["order"]["status"], "paid");
    assert_eq!(v["order"]["note"], "bank 12");
    let paid_at = v["order"]["paidAt"].clone();
    let a = account(&user).await;
    assert_eq!(a["subscription"]["planName"], "Basic");
    let expires = a["subscription"]["expiresAt"].as_i64().unwrap();
    assert!((expires - now_ms() - 30 * DAY_MS).abs() < 60_000);
    let (s, v) = admin.post(&paid_path, json!({})).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["order"]["paidAt"], paid_at);
    let (s, _, _) = admin.send(Method::POST, &paid_path, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(account(&user).await["subscription"]["expiresAt"], expires);
    // The buyer does not see the admin's note.
    let (_, list) = user.get("/api/billing/orders").await;
    assert_eq!(list["orders"][0]["note"], Value::Null);
    let (_, stats) = admin.get("/api/admin/stats").await;
    assert_eq!(stats["pendingOrders"], 0);
    assert_eq!(stats["subscribers"], 1);
    assert_eq!(
        stats["revenue"],
        json!([{ "currency": "USD", "last30Minor": 500, "totalMinor": 500 }])
    );
    // A cancelled order cannot be paid; a paid one cannot be cancelled.
    let (s, _) = admin
        .post(&format!("/api/admin/orders/{first_id}/paid"), json!({}))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = admin
        .post(&format!("/api/admin/orders/{second_id}/cancel"), json!({}))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Cancel by the buyer and by the admin.
    let (_, v) = user
        .post("/api/billing/orders", json!({ "planId": pro["id"] }))
        .await;
    let id = v["order"]["id"].as_str().unwrap().to_owned();
    let (s, _) = other
        .post(&format!("/api/billing/orders/{id}/cancel"), json!({}))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = user
        .post(&format!("/api/billing/orders/{id}/cancel"), json!({}))
        .await;
    assert_eq!(
        (s, v["order"]["status"].as_str()),
        (StatusCode::OK, Some("cancelled"))
    );
    let (s, _) = user
        .post(&format!("/api/billing/orders/{id}/cancel"), json!({}))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (_, v) = user
        .post("/api/billing/orders", json!({ "planId": pro["id"] }))
        .await;
    let id = v["order"]["id"].as_str().unwrap().to_owned();
    let (s, v) = admin
        .post(
            &format!("/api/admin/orders/{id}/cancel"),
            json!({ "note": "no payment" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["order"]["note"], "no payment");
    // The subscription was not touched by any of it.
    assert_eq!(account(&user).await["subscription"]["planName"], "Basic");

    // Manual payments switched off: only free plans can be ordered.
    admin
        .patch("/api/admin/site", json!({ "manualPayments": false }))
        .await;
    let (s, _) = user
        .post("/api/billing/orders", json!({ "planId": pro["id"] }))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn renewals_replacements_and_limit_copies() {
    let app = production().await;
    let admin = app.admin().await;
    let user = signup(&app, "sam").await;
    let uid = me(&user).await["id"].as_str().unwrap().to_owned();
    let basic = create_plan(&admin, plan_body("Basic", 500, 30)).await;
    let pro = create_plan(&admin, plan_body("Pro", 900, 10)).await;
    let mut life = plan_body("Lifetime", 5000, 0);
    life["maxRooms"] = json!(5);
    let life = create_plan(&admin, life).await;

    let buy = |plan: &Value| {
        let plan = plan["id"].clone();
        let user = &user;
        let admin = &admin;
        async move {
            let (_, v) = user
                .post("/api/billing/orders", json!({ "planId": plan }))
                .await;
            let id = v["order"]["id"].as_str().unwrap().to_owned();
            let (s, v) = admin
                .post(&format!("/api/admin/orders/{id}/paid"), json!({}))
                .await;
            assert_eq!(s, StatusCode::OK, "{v}");
            account(user).await["subscription"].clone()
        }
    };

    let s1 = buy(&basic).await;
    let e1 = s1["expiresAt"].as_i64().unwrap();
    // Same plan: extended by the period, start kept.
    let s2 = buy(&basic).await;
    assert_eq!(s2["expiresAt"].as_i64().unwrap(), e1 + 30 * DAY_MS);
    assert_eq!(s2["startedAt"], s1["startedAt"]);

    // Editing the plan does not change what was bought…
    let bid = basic["id"].as_str().unwrap();
    admin
        .patch(
            &format!("/api/admin/plans/{bid}"),
            json!({ "maxRooms": 9, "name": "Basic+" }),
        )
        .await;
    let a = account(&user).await;
    assert_eq!(a["limits"]["maxRooms"], 2);
    assert_eq!(a["subscription"]["planName"], "Basic");
    // …until the next period of it is paid, which refreshes the limits.
    let s3 = buy(&basic).await;
    assert_eq!(s3["limits"]["maxRooms"], 9);
    assert_eq!(s3["planName"], "Basic+");
    assert_eq!(s3["expiresAt"].as_i64().unwrap(), e1 + 60 * DAY_MS);

    // Another plan replaces: starts now, its own period, no time carried over.
    let s4 = buy(&pro).await;
    assert_eq!(s4["planId"], pro["id"]);
    let start = s4["startedAt"].as_i64().unwrap();
    assert_eq!(s4["expiresAt"].as_i64().unwrap(), start + 10 * DAY_MS);

    // Period 0: never expires; renewing keeps it that way.
    let s5 = buy(&life).await;
    assert_eq!(s5["expiresAt"], Value::Null);
    assert_eq!(s5["active"], true);
    assert_eq!(buy(&life).await["expiresAt"], Value::Null);

    // An admin grant sets exactly what is given.
    let at = now_ms() + 5 * DAY_MS;
    let (s, v) = admin
        .post(
            &format!("/api/admin/users/{uid}/subscription"),
            json!({ "planId": basic["id"], "expiresAt": at }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["subscription"]["expiresAt"], at);
    assert_eq!(v["user"]["storageBytes"], 0);
    let (s, v) = admin
        .post(
            &format!("/api/admin/users/{uid}/subscription"),
            json!({ "planId": pro["id"], "expiresAt": null }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["user"]["subscription"]["expiresAt"], Value::Null);
    let (s, v) = admin
        .post(
            &format!("/api/admin/users/{uid}/subscription"),
            json!({ "planId": basic["id"] }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let e = v["user"]["subscription"]["expiresAt"].as_i64().unwrap();
    assert!((e - now_ms() - 30 * DAY_MS).abs() < 60_000);
    let (_, orders) = admin.get("/api/admin/orders?q=sam").await;
    let admin_orders = orders["orders"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["provider"] == "admin")
        .count();
    assert_eq!(admin_orders, 3);
    // Revoke.
    let (s, v) = admin
        .post(
            &format!("/api/admin/users/{uid}/subscription"),
            json!({ "planId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["user"]["subscription"]["active"], false);
    assert_eq!(caps(&me(&user).await), [false; 4]);
    let (s, _) = admin
        .post(
            "/api/admin/users/nobody/subscription",
            json!({ "planId": null }),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = admin
        .post(
            &format!("/api/admin/users/{uid}/subscription"),
            json!({ "planId": "nope" }),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The admin user list: e-mail, subscription, storage.
    let (_, list) = admin.get("/api/admin/users").await;
    let sam = list["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["username"] == "sam")
        .unwrap()
        .clone();
    assert_eq!(sam["email"], "sam@example.com");
    assert_eq!(sam["guest"], false);
    assert_eq!(sam["subscription"]["planName"], "Basic+");
    assert_eq!(sam["storageBytes"], 0);
    assert_eq!(caps(&sam), [false; 4]);
}

#[tokio::test]
async fn vouchers() {
    let app = production().await;
    let admin = app.admin().await;
    let a = signup(&app, "anna").await;
    let b = signup(&app, "bert").await;
    let c = signup(&app, "cleo").await;
    let mut hidden = plan_body("Gift", 500, 30);
    hidden["visible"] = json!(false);
    let plan = create_plan(&admin, hidden).await;

    for (body, field) in [
        (json!({ "planId": plan["id"], "count": 0 }), "count"),
        (json!({ "planId": plan["id"], "count": 501 }), "count"),
        (json!({ "planId": plan["id"], "maxUses": 0 }), "maxUses"),
        (
            json!({ "planId": plan["id"], "periodDays": -1 }),
            "periodDays",
        ),
        (
            json!({ "planId": plan["id"], "expiresInDays": 0 }),
            "expiresInDays",
        ),
    ] {
        let (s, v) = admin.post("/api/admin/vouchers", body).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
        assert!(
            v["error"]["message"].as_str().unwrap().contains(field),
            "{v}"
        );
        assert_eq!(v["error"]["field"], field, "{v}");
    }
    let (s, _) = admin
        .post("/api/admin/vouchers", json!({ "planId": "nope" }))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, v) = admin
        .post(
            "/api/admin/vouchers",
            json!({ "planId": plan["id"], "count": 3, "maxUses": 2, "periodDays": 7,
                    "note": "launch" }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let codes: Vec<String> = v["vouchers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["code"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(codes.len(), 3);
    for code in &codes {
        assert_eq!(code.len(), 19);
        assert!(code.chars().enumerate().all(|(i, ch)| if i % 5 == 4 {
            ch == '-'
        } else {
            "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(ch)
        }));
    }
    assert_eq!(v["vouchers"][0]["planName"], "Gift");
    assert_eq!(v["vouchers"][0]["uses"], 0);
    assert_eq!(v["vouchers"][0]["note"], "launch");

    let (s, _) = admin
        .patch(
            "/api/admin/site",
            json!({ "paymentInstructions": "Bank 1234" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    // Without dashes, lower case: accepted. The voucher's period applies.
    let raw = codes[0].replace('-', "").to_lowercase();
    let (s, v) = a.post("/api/billing/redeem", json!({ "code": raw })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["order"]["provider"], "voucher");
    assert_eq!(v["order"]["status"], "paid");
    assert_eq!(v["order"]["amountMinor"], 0);
    assert_eq!(v["order"]["reference"], codes[0].as_str());
    assert_eq!(v["order"]["periodDays"], 7);
    assert_eq!(v["account"]["paymentInstructions"], "Bank 1234");
    assert_eq!(v["account"]["subscription"]["planName"], "Gift");
    let e = v["account"]["subscription"]["expiresAt"].as_i64().unwrap();
    assert!((e - now_ms() - 7 * DAY_MS).abs() < 60_000);
    assert_eq!(caps(&me(&a).await), [true, true, true, false]);

    // One use per user; the uniform answer for everything that is not valid.
    let (s, msg) = a
        .post("/api/billing/redeem", json!({ "code": codes[0] }))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let message = msg["error"]["message"].clone();
    let (s, _) = b
        .post(
            "/api/billing/redeem",
            json!({ "code": format!(" {} ", codes[0]) }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    // Used up (max 2).
    let (s, v) = c
        .post("/api/billing/redeem", json!({ "code": codes[0] }))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(v["error"]["message"], message);
    let (s, v) = c
        .post(
            "/api/billing/redeem",
            json!({ "code": "AAAA-BBBB-CCCC-DDDD" }),
        )
        .await;
    assert_eq!(
        (s, &v["error"]["message"]),
        (StatusCode::NOT_FOUND, &message)
    );
    let (s, v) = c
        .post("/api/billing/redeem", json!({ "code": "nonsense" }))
        .await;
    assert_eq!(
        (s, &v["error"]["message"]),
        (StatusCode::NOT_FOUND, &message)
    );

    // Expired codes.
    let (_, v) = admin
        .post(
            "/api/admin/vouchers",
            json!({ "planId": plan["id"], "expiresInDays": 1 }),
        )
        .await;
    let expiring = v["vouchers"][0]["code"].as_str().unwrap().to_owned();
    let db = open_db(&app).await;
    sqlx::query("UPDATE vouchers SET expires_at = ? WHERE code = ?")
        .bind(now_ms() - 1)
        .bind(expiring.replace('-', ""))
        .execute(&db)
        .await
        .unwrap();
    let (s, v) = c
        .post("/api/billing/redeem", json!({ "code": expiring }))
        .await;
    assert_eq!(
        (s, &v["error"]["message"]),
        (StatusCode::NOT_FOUND, &message)
    );

    // List and delete (either spelling).
    let (_, list) = admin.get("/api/admin/vouchers").await;
    let vs = list["vouchers"].as_array().unwrap();
    assert_eq!(vs.len(), 4);
    assert_eq!(vs[0]["code"], expiring.as_str());
    let used = vs.iter().find(|v| v["code"] == codes[0].as_str()).unwrap();
    assert_eq!(used["uses"], 2);
    let (s, _) = admin
        .delete(&format!("/api/admin/vouchers/{}", codes[1].to_lowercase()))
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = admin
        .delete(&format!("/api/admin/vouchers/{}", codes[1]))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = c
        .post("/api/billing/redeem", json!({ "code": codes[1] }))
        .await;
    assert_eq!(
        (s, &v["error"]["message"]),
        (StatusCode::NOT_FOUND, &message)
    );

    // Rate limit: 10 attempts per user per 10 minutes (c has used 5).
    for _ in 0..5 {
        let (s, _) = c.post("/api/billing/redeem", json!({ "code": "x" })).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
    let (s, _) = c
        .post("/api/billing/redeem", json!({ "code": codes[2] }))
        .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    // Per user: another account is unaffected.
    let (s, _) = b
        .post("/api/billing/redeem", json!({ "code": codes[2] }))
        .await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn payment_instructions_are_for_accounts_only() {
    let app = production().await;
    let admin = app.admin().await;
    let user = signup(&app, "sam").await;
    assert_eq!(account(&user).await["paymentInstructions"], "");

    let set = async |body: Value| {
        let (s, v) = admin.patch("/api/admin/site", body).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    };
    set(json!({ "paymentInstructions": "Bank 1234\nName: Sam" })).await;
    assert_eq!(
        account(&user).await["paymentInstructions"],
        "Bank 1234\nName: Sam"
    );
    // Never in the public site info.
    let (s, site) = app.client().get("/api/site").await;
    assert_eq!(s, StatusCode::OK);
    assert!(!site.to_string().contains("Bank 1234"), "{site}");
    assert!(site.get("paymentInstructions").is_none());

    set(json!({ "manualPayments": false })).await;
    assert_eq!(account(&user).await["paymentInstructions"], "");
}

#[tokio::test]
async fn site_settings() {
    let app = production().await;
    let admin = app.admin().await;
    let anon = app.client();
    let user = signup(&app, "sam").await;

    let (s, site) = anon.get("/api/site").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(site["mode"], "production");
    assert_eq!(site["edition"], "production");
    // The owner's plan decides, not the private-mode setting (off by default).
    assert_eq!(site["guestLinks"], true);
    assert_eq!(site["siteName"], "Sameframe");
    assert_eq!(site["tagline"], "Watch together, in sync.");
    assert_eq!(site["githubUrl"], "https://github.com/m2hs4n/Sameframe");
    assert_eq!(site["showGithub"], true);
    assert_eq!(site["signupOpen"], true);
    assert_eq!(site["demo"], false);
    assert_eq!(site["hasTerms"], false);
    assert_eq!(site["passwordMinLength"], 8);
    assert_eq!(site["payments"], json!({ "manual": true, "stripe": false }));
    assert!(site["version"].is_string());

    let (s, v) = admin.get("/api/admin/site").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        v["settings"]["demo"],
        json!({ "enabled": false, "media": null, "seats": 2 })
    );
    assert_eq!(v["settings"]["guestLinks"], false);
    let (s, _) = user.get("/api/admin/site").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = user
        .patch("/api/admin/site", json!({ "siteName": "x" }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    for (patch, field) in [
        (json!({ "siteName": "" }), "siteName"),
        (json!({ "tagline": "x".repeat(121) }), "tagline"),
        (json!({ "heroTitle": "x".repeat(81) }), "heroTitle"),
        (json!({ "heroText": "x".repeat(301) }), "heroText"),
        (json!({ "contact": "x".repeat(201) }), "contact"),
        (
            json!({ "paymentInstructions": "x".repeat(2001) }),
            "paymentInstructions",
        ),
        (json!({ "privacy": "x".repeat(50_001) }), "privacy"),
        (json!({ "signupOpen": 1 }), "signupOpen"),
        (json!({ "demo": { "seats": 0 } }), "demo.seats"),
        (
            json!({ "demo": { "media": { "kind": "url", "url": "ftp://x/a.mp4" } } }),
            "demo.media.url",
        ),
        (
            json!({ "demo": { "media": { "kind": "url", "url": "https://example.com/page" } } }),
            "demo.media.url",
        ),
        (
            json!({ "demo": { "media": { "kind": "file", "fileId": "nope" } } }),
            "demo.media.fileId",
        ),
        (json!({ "nope": true }), "nope"),
    ] {
        let (s, v) = admin.patch("/api/admin/site", patch.clone()).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{patch}: {v}");
        assert!(
            v["error"]["message"].as_str().unwrap().contains(field),
            "{patch}: {v}"
        );
        assert_eq!(v["error"]["field"], field, "{v}");
    }
    // Nothing of a refused patch was stored.
    assert_eq!(anon.get("/api/site").await.1["siteName"], "Sameframe");

    let (s, v) = admin
        .patch(
            "/api/admin/site",
            json!({ "siteName": " Movie Club ", "terms": "Be nice.\r\nNo <b>markup</b>.",
                    "showGithub": false, "contact": "hi@example.com",
                    "demo": { "enabled": true, "seats": 3,
                              "media": { "kind": "url",
                                         "url": "https://youtu.be/dQw4w9WgXcQ" } } }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v["settings"]["demo"]["media"],
        json!({ "kind": "url", "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ" })
    );
    // A partial demo patch merges.
    let (_, v) = admin
        .patch("/api/admin/site", json!({ "demo": { "seats": 4 } }))
        .await;
    assert_eq!(v["settings"]["demo"]["enabled"], true);
    assert_eq!(v["settings"]["demo"]["seats"], 4);
    let (_, site) = anon.get("/api/site").await;
    assert_eq!(site["siteName"], "Movie Club");
    assert_eq!(site["showGithub"], false);
    assert_eq!(site["contact"], "hi@example.com");
    assert_eq!(site["demo"], true);
    assert_eq!(site["hasTerms"], true);
    assert_eq!(site["hasPrivacy"], false);
    let (s, v) = anon.get("/api/site/legal/terms").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["text"], "Be nice.\nNo <b>markup</b>.");
    assert_eq!(
        anon.get("/api/site/legal/privacy").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        anon.get("/api/site/legal/other").await.0,
        StatusCode::NOT_FOUND
    );

    // HLS and direct media links are accepted too; demo off → `demo: false`.
    for url in [
        "https://cdn.example.com/live/x.m3u8",
        "https://cdn.example.com/a.mp4",
    ] {
        let (s, v) = admin
            .patch(
                "/api/admin/site",
                json!({ "demo": { "media": { "kind": "url", "url": url } } }),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{url}: {v}");
    }
    admin
        .patch("/api/admin/site", json!({ "demo": { "enabled": false } }))
        .await;
    assert_eq!(anon.get("/api/site").await.1["demo"], false);

    // A library file: ready and owned by an admin.
    let db = open_db(&app).await;
    let admin_id = me(&admin).await["id"].as_str().unwrap().to_owned();
    let user_id = me(&user).await["id"].as_str().unwrap().to_owned();
    for (id, owner, status) in [
        ("f-admin", &admin_id, "ready"),
        ("f-busy", &admin_id, "processing"),
        ("f-user", &user_id, "ready"),
    ] {
        sqlx::query(
            "INSERT INTO files (id, name, storage_path, size, mime, kind, status, owner_id,
                 source, created_at)
             VALUES (?, 'Film', 'media/x.mp4', 1, 'video/mp4', 'video', ?, ?, 'upload', 0)",
        )
        .bind(id)
        .bind(status)
        .bind(owner)
        .execute(&db)
        .await
        .unwrap();
    }
    for (id, ok) in [("f-admin", true), ("f-busy", false), ("f-user", false)] {
        let (s, v) = admin
            .patch(
                "/api/admin/site",
                json!({ "demo": { "media": { "kind": "file", "fileId": id } } }),
            )
            .await;
        assert_eq!(s == StatusCode::OK, ok, "{id}: {v}");
    }
}

/// `id, username, can_upload, email, guest_room_id`.
type UserCols = (String, String, bool, Option<String>, Option<String>);

/// A database created by 0.1 (migrations 0001–0004) is migrated without loss.
#[tokio::test]
async fn migration_0005_keeps_existing_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.db");
    let opts = SqliteConnectOptions::from_str("sqlite://")
        .unwrap()
        .filename(&path)
        .create_if_missing(true)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap();
    let mut old = sqlx::migrate!("./migrations");
    old.migrations = Cow::Owned(
        old.migrations
            .iter()
            .filter(|m| m.version <= 4)
            .cloned()
            .collect(),
    );
    assert_eq!(old.migrations.len(), 4);
    old.run(&pool).await.unwrap();
    for sql in [
        "INSERT INTO users (id, username, display_name, password_hash, role, can_upload,
             avatar_color, created_at)
         VALUES ('u1', 'admin', 'Admin', 'h', 'admin', 1, '#000000', 1),
                ('u2', 'sam', 'Sam', 'h', 'user', 1, '#111111', 2)",
        "INSERT INTO rooms (id, name, owner_id, created_at, last_active_at)
         VALUES ('r1', 'Room', 'u2', 3, 4)",
        "INSERT INTO room_members (room_id, user_id, joined_at, last_seen_at)
         VALUES ('r1', 'u1', 5, 6)",
        "INSERT INTO folders (id, parent_id, name, created_by, created_at)
         VALUES ('d1', NULL, 'Films', 'u2', 7), ('d2', 'd1', 'Old', 'u1', 8)",
        "INSERT INTO files (id, folder_id, name, storage_path, size, mime, kind, status,
             owner_id, source, created_at)
         VALUES ('f1', 'd2', 'Film', 'media/f1.mp4', 1234, 'video/mp4', 'video', 'ready',
                 'u2', 'upload', 9)",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    pool.close().await;

    let db = sameframe_server::db::connect(&path).await.unwrap();
    let users: Vec<UserCols> = sqlx::query_as(
        "SELECT id, username, can_upload, email, guest_room_id FROM users ORDER BY id",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(
        users,
        [
            ("u1".into(), "admin".into(), true, None, None),
            ("u2".into(), "sam".into(), true, None, None)
        ]
    );
    let room: (String, String, bool, Option<String>, bool) = sqlx::query_as(
        "SELECT name, owner_id, guest_access, guest_token, demo FROM rooms WHERE id = 'r1'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(room, ("Room".into(), "u2".into(), false, None, false));
    let members: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM room_members")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(members, 1);
    let folders: Vec<(String, Option<String>, String, Option<String>)> =
        sqlx::query_as("SELECT id, parent_id, name, owner_id FROM folders ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(
        folders,
        [
            ("d1".into(), None, "Films".into(), None),
            ("d2".into(), Some("d1".into()), "Old".into(), None)
        ]
    );
    let file: (Option<String>, i64, Option<String>) =
        sqlx::query_as("SELECT folder_id, size, owner_id FROM files WHERE id = 'f1'")
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(file, (Some("d2".into()), 1234, Some("u2".into())));

    // Sibling names are now unique per owner (and still within the shared library).
    let insert = |id: &'static str, owner: Option<&'static str>| {
        sqlx::query(
            "INSERT INTO folders (id, parent_id, name, created_at, owner_id)
             VALUES (?, NULL, 'FILMS', 10, ?)",
        )
        .bind(id)
        .bind(owner)
        .execute(&db)
    };
    assert!(insert("d3", None).await.is_err());
    insert("d4", Some("u2")).await.unwrap();
    assert!(insert("d5", Some("u2")).await.is_err());
    insert("d6", Some("u1")).await.unwrap();
    // E-mail addresses are unique regardless of case.
    sqlx::query("UPDATE users SET email = 'Sam@Example.com' WHERE id = 'u2'")
        .execute(&db)
        .await
        .unwrap();
    assert!(
        sqlx::query("UPDATE users SET email = 'sam@example.COM' WHERE id = 'u1'")
            .execute(&db)
            .await
            .is_err()
    );
    // The new tables exist and the account still works through the API layer's queries.
    let user = sameframe_server::db::users::by_email(&db, "SAM@example.com")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.username, "sam");
    for table in [
        "settings",
        "plans",
        "subscriptions",
        "orders",
        "vouchers",
        "voucher_uses",
    ] {
        let n: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}"))
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(n, 0, "{table}");
    }
    db.close().await;
}
