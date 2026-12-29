//! Session tokens and the `sameframe_session` cookie.

use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue};

use crate::db;
use crate::state::AppState;
use crate::util;

pub const COOKIE_NAME: &str = "sameframe_session";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Sessions are re-stamped (sliding expiry) at most this often to keep writes rare.
pub const TOUCH_INTERVAL_MS: i64 = 10 * 60 * 1000;

/// A 258-bit random token (43 URL-safe characters).
pub fn new_token() -> String {
    util::random_id(43)
}

pub fn hash_token(token: &str) -> [u8; 32] {
    util::sha256(token.as_bytes())
}

/// The session token from the request's `Cookie` header(s).
pub fn token_from_headers(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE_NAME)
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty())
}

/// A guest session lasts this long, whatever `SAMEFRAME_SESSION_DAYS` says, and does not
/// slide (PRODUCTION §3.3).
pub const GUEST_LIFETIME_MS: i64 = DAY_MS;

pub fn lifetime_ms(state: &AppState) -> i64 {
    state.config.session_days * DAY_MS
}

/// `Set-Cookie` value carrying `token` for the configured lifetime.
pub fn cookie(state: &AppState, token: &str) -> HeaderValue {
    cookie_for(state, token, lifetime_ms(state))
}

/// `Set-Cookie` value carrying `token` for `lifetime_ms`.
pub fn cookie_for(state: &AppState, token: &str, lifetime_ms: i64) -> HeaderValue {
    let max_age = lifetime_ms.max(0) / 1000;
    let secure = if state.config.secure_cookies() {
        "; Secure"
    } else {
        ""
    };
    HeaderValue::from_str(&format!(
        "{COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}"
    ))
    .expect("cookie is valid ASCII")
}

/// `Set-Cookie` value that removes the cookie.
pub fn clear_cookie(state: &AppState) -> HeaderValue {
    let secure = if state.config.secure_cookies() {
        "; Secure"
    } else {
        ""
    };
    HeaderValue::from_str(&format!(
        "{COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}"
    ))
    .expect("cookie is valid ASCII")
}

/// Creates a session for `user_id` and returns the headers that set its cookie.
pub async fn start(
    state: &AppState,
    user_id: &str,
    user_agent: Option<&str>,
) -> sqlx::Result<HeaderMap> {
    let token = new_token();
    let now = util::now_ms();
    let ua = user_agent.map(|u| u.char_indices().nth(300).map_or(u, |(i, _)| &u[..i]));
    db::sessions::insert(
        &state.db,
        &hash_token(&token),
        user_id,
        now,
        now + lifetime_ms(state),
        ua,
    )
    .await?;
    let mut headers = HeaderMap::new();
    headers.insert(SET_COOKIE, cookie(state, &token));
    Ok(headers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cookie_header() {
        let mut h = HeaderMap::new();
        h.insert(
            COOKIE,
            "a=1; sameframe_session=tok123; b=2".parse().unwrap(),
        );
        assert_eq!(token_from_headers(&h), Some("tok123"));
        let mut h = HeaderMap::new();
        h.insert(COOKIE, "sameframe_session=".parse().unwrap());
        assert_eq!(token_from_headers(&h), None);
        assert_eq!(new_token().len(), 43);
    }
}
