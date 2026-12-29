//! `/auth/*`, `/invites/{code}` (PROTOCOL §2.2).

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::header::{SET_COOKIE, USER_AGENT};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Body;
use crate::auth::{
    AuthUser, password, session, validate_color, validate_display_name, validate_email,
    validate_password, validate_username,
};
use crate::db;
use crate::db::users::{NewUser, UserRow};
use crate::entitlements;
use crate::error::{ApiError, ApiResult};
use crate::room::actor::SessionFilter;
use crate::room::protocol::KickReason;
use crate::security::ClientIp;
use crate::state::AppState;
use crate::util;

/// Request bodies of the credential endpoints are tiny; anything bigger is refused before
/// it is buffered.
pub const CREDENTIALS_BODY_LIMIT: usize = 8 * 1024;

pub fn router() -> Router<AppState> {
    let small = || DefaultBodyLimit::max(CREDENTIALS_BODY_LIMIT);
    Router::new()
        .route("/auth/login", post(login).layer(small()))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me).patch(update_me))
        .route("/auth/password", post(change_password).layer(small()))
        .route("/auth/register", post(register).layer(small()))
        .route("/invites/{code}", get(invite_valid))
}

/// Routes that exist only in production mode (absent → `404` in private mode).
pub fn production_router() -> Router<AppState> {
    Router::new().route(
        "/auth/signup",
        post(signup).layer(DefaultBodyLimit::max(CREDENTIALS_BODY_LIMIT)),
    )
}

fn wrong_credentials() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "Wrong username or password.",
    )
}

/// `{ user }` with the effective capability flags.
async fn user_json(state: &AppState, u: &UserRow) -> ApiResult<Json<Value>> {
    let user = entitlements::own_user_api(&state.db, state.config.mode, u).await?;
    Ok(Json(json!({ "user": user })))
}

fn user_agent(headers: &HeaderMap) -> Option<&str> {
    headers.get(USER_AGENT).and_then(|v| v.to_str().ok())
}

#[derive(Deserialize)]
struct LoginReq {
    username: String,
    password: String,
}

async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Body(req): Body<LoginReq>,
) -> ApiResult<impl IntoResponse> {
    let now = util::now_ms();
    let login = req.username.trim();
    // The username or the e-mail address (PRODUCTION §3.1). No account can have an invalid
    // name or address: refuse it before it costs a limiter entry or an Argon2 run.
    let by_email = login.contains('@');
    let valid = if by_email {
        validate_email(login).is_ok()
    } else {
        validate_username(login).is_ok()
    };
    if !valid {
        return Err(wrong_credentials());
    }
    let Some(attempt) = state.login_limiter.reserve(&ip, login, now) else {
        return Err(ApiError::rate_limited(
            "Too many sign-in attempts. Try again in a few minutes.",
        ));
    };
    let user = if by_email {
        db::users::by_email(&state.db, login).await?
    } else {
        db::users::by_username(&state.db, login).await?
    };
    // Guests have no usable password; never let one sign in this way.
    let user = user.filter(|u| !u.is_guest());
    let ok = password::verify(req.password, user.as_ref().map(|u| u.password_hash.clone())).await;
    let user = match user {
        Some(u) if ok => u,
        _ => {
            attempt.failed();
            return Err(wrong_credentials());
        }
    };
    if user.disabled {
        attempt.release();
        return Err(ApiError::forbidden("This account has been disabled."));
    }
    attempt.succeeded();
    let mut user = user;
    let cookie = session::start(&state, &user.id, user_agent(&headers)).await?;
    db::users::touch_seen(&state.db, &user.id, now).await?;
    user.last_seen_at = Some(now);
    Ok((cookie, user_json(&state, &user).await?))
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<impl IntoResponse> {
    if let Some(token) = session::token_from_headers(&headers) {
        let hash = session::hash_token(token);
        if let Some(found) = db::sessions::lookup(&state.db, &hash, util::now_ms()).await? {
            if found.user.is_guest() {
                // A guest ends with their session (PRODUCTION §3.3).
                crate::guests::remove(&state, &found.user, KickReason::SignedOut).await?;
                let mut h = HeaderMap::new();
                h.insert(SET_COOKIE, session::clear_cookie(&state));
                return Ok((StatusCode::NO_CONTENT, h));
            }
            db::sessions::delete(&state.db, &hash).await?;
            state
                .rooms
                .end_sessions(
                    &found.user.id,
                    SessionFilter::Only(hash),
                    KickReason::SignedOut,
                )
                .await;
        }
    }
    let mut h = HeaderMap::new();
    h.insert(SET_COOKIE, session::clear_cookie(&state));
    Ok((StatusCode::NO_CONTENT, h))
}

/// Returns the current user and re-issues the cookie so its lifetime slides with use.
async fn me(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
) -> impl IntoResponse {
    let mut h = HeaderMap::new();
    // A guest's session does not slide, so neither does their cookie.
    if let Some(token) = session::token_from_headers(&headers).filter(|_| !auth.user.is_guest()) {
        h.insert(SET_COOKIE, session::cookie(&state, token));
    }
    (h, Json(json!({ "user": auth.to_api() })))
}

/// `400 wrong_password`: the current password does not match.
pub(super) fn wrong_password() -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "wrong_password",
        "Your current password is not correct.",
    )
}

/// Checks the signed-in user's current password: `429` after 10 wrong ones within 5
/// minutes (per user), `400 wrong_password` for a wrong one. Only failures count.
pub(super) async fn check_password(
    state: &AppState,
    user: &UserRow,
    password: String,
) -> ApiResult<()> {
    if !state.password_limiter.allows(&user.id, util::now_ms()) {
        return Err(ApiError::rate_limited(
            "Too many wrong passwords. Try again in a few minutes.",
        ));
    }
    if password::verify(password, Some(user.password_hash.clone())).await {
        Ok(())
    } else {
        state.password_limiter.hit(&user.id, util::now_ms());
        Err(wrong_password())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateMe {
    display_name: Option<String>,
    avatar_color: Option<String>,
    /// A new address needs `password` (PRODUCTION §10.1); `null` clears it in private mode.
    #[serde(default, deserialize_with = "crate::room::protocol::present")]
    email: Option<Option<String>>,
    password: Option<String>,
}

async fn update_me(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<UpdateMe>,
) -> ApiResult<Json<Value>> {
    let display_name = req
        .display_name
        .map(|n| validate_display_name(&n))
        .transpose()?;
    let avatar_color = req.avatar_color.map(|c| validate_color(&c)).transpose()?;
    if let Some(email) = &req.email {
        if let Some(e) = email.as_deref().filter(|e| !e.trim().is_empty()) {
            validate_email(e)?;
        }
        let password = req.password.clone().unwrap_or_default();
        check_password(&state, &auth.user, password).await?;
        super::admin::set_email(&state, &auth.user.id, email.as_deref()).await?;
    }
    // Only the profile columns: a stale snapshot must never write back role, flags or
    // `disabled` that an admin changed meanwhile.
    let user = db::users::update_profile(
        &state.db,
        &auth.user.id,
        display_name.as_deref(),
        avatar_color.as_deref(),
    )
    .await?
    .ok_or_else(ApiError::unauthorized)?;
    state.rooms.user_updated(user.brief()).await;
    Ok(Json(
        json!({ "user": auth.entitlement.own_user_api(&user) }),
    ))
}

#[derive(Deserialize)]
struct ChangePassword {
    current: String,
    new: String,
}

async fn change_password(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<ChangePassword>,
) -> ApiResult<StatusCode> {
    validate_password(&req.new, state.config.password_min_length)?;
    let user = auth.user;
    let wrong = wrong_password;
    check_password(&state, &user, req.current).await?;
    let hash = password::hash(req.new).await?;
    // Only if the hash we verified against is still current (an admin may have reset it).
    if !db::users::replace_password(&state.db, &user.id, &user.password_hash, &hash).await? {
        return Err(wrong());
    }
    db::sessions::delete_for_user(&state.db, &user.id, Some(&auth.session)).await?;
    state
        .rooms
        .end_sessions(
            &user.id,
            SessionFilter::Except(auth.session),
            KickReason::SignedOut,
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn invite_valid(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> ApiResult<Json<Value>> {
    let valid = db::invites::get_valid(&state.db, &code, util::now_ms())
        .await?
        .is_some();
    Ok(Json(json!({ "valid": valid })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisterReq {
    code: String,
    username: String,
    password: String,
    display_name: Option<String>,
}

async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Body(req): Body<RegisterReq>,
) -> ApiResult<impl IntoResponse> {
    let username = req.username.trim();
    validate_username(username)?;
    validate_password(&req.password, state.config.password_min_length)?;
    let display_name = match req.display_name.as_deref() {
        Some(d) if !d.trim().is_empty() => validate_display_name(d)?,
        _ => username.to_owned(),
    };
    let now = util::now_ms();
    let invalid = || ApiError::forbidden("This invite link is invalid or has expired.");
    let invite = db::invites::get_valid(&state.db, &req.code, now)
        .await?
        .ok_or_else(invalid)?;
    let hash = password::hash(req.password).await?;

    let mut tx = state.db.begin().await?;
    if !db::invites::consume(&mut *tx, &invite.code, now).await? {
        return Err(invalid());
    }
    let color = db::users::pick_avatar_color();
    let new = NewUser {
        username,
        display_name: &display_name,
        password_hash: &hash,
        role: "user",
        caps: invite.caps(),
        avatar_color: &color,
        email: None,
    };
    let user = match db::users::insert(&mut *tx, &util::new_id(), &new, now).await {
        Ok(u) => u,
        Err(e) if db::users::is_unique_violation(&e) => {
            return Err(ApiError::conflict("That username is taken.").with_field("username"));
        }
        Err(e) => return Err(e.into()),
    };
    tx.commit().await?;

    let cookie = session::start(&state, &user.id, user_agent(&headers)).await?;
    Ok((cookie, user_json(&state, &user).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignupReq {
    username: String,
    email: String,
    password: String,
    display_name: Option<String>,
}

/// `POST /auth/signup` (production only, PRODUCTION §3.1): open sign-up with an e-mail address.
async fn signup(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Body(req): Body<SignupReq>,
) -> ApiResult<impl IntoResponse> {
    let site = crate::site::load(&state.db).await?;
    if !site.signup_open {
        return Err(ApiError::signup_closed());
    }
    let username = req.username.trim();
    validate_username(username)?;
    let email = validate_email(&req.email)?;
    validate_password(&req.password, state.config.password_min_length)?;
    let display_name = match req.display_name.as_deref() {
        Some(d) if !d.trim().is_empty() => validate_display_name(d)?,
        _ => username.to_owned(),
    };
    // Counted after validation: a typo in the form does not use up the hour's sign-ups,
    // but every attempt that reaches the database (also a taken name) does.
    let now = util::now_ms();
    if !state.signup_limiter.hit_ip(&ip, now) {
        return Err(ApiError::rate_limited(
            "Too many sign-ups from your network. Try again later.",
        ));
    }
    let username_taken = || ApiError::conflict("That username is taken.").with_field("username");
    let email_taken =
        || ApiError::conflict("That e-mail address is already registered.").with_field("email");
    if db::users::by_username(&state.db, username).await?.is_some() {
        return Err(username_taken());
    }
    if db::users::by_email(&state.db, &email).await?.is_some() {
        return Err(email_taken());
    }
    let hash = password::hash(req.password).await?;
    let color = db::users::pick_avatar_color();
    // The stored flags are ignored for role `user` in production mode (derived from the plan).
    let new = NewUser {
        username,
        display_name: &display_name,
        password_hash: &hash,
        role: "user",
        caps: db::users::Caps {
            create_rooms: false,
            upload: false,
            download: false,
            manage_library: false,
        },
        avatar_color: &color,
        email: Some(&email),
    };
    let user = match db::users::insert(&state.db, &util::new_id(), &new, now).await {
        Ok(u) => u,
        Err(e) if db::users::is_email_violation(&e) => return Err(email_taken()),
        Err(e) if db::users::is_unique_violation(&e) => return Err(username_taken()),
        Err(e) => return Err(e.into()),
    };
    let cookie = session::start(&state, &user.id, user_agent(&headers)).await?;
    Ok((StatusCode::CREATED, cookie, user_json(&state, &user).await?))
}
