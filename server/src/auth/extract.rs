//! Axum extractors for authenticated requests.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;

use super::session;
use crate::config::Mode;
use crate::db::users::{Caps, User, UserRow};
use crate::db::{self, Scope};
use crate::entitlements::{self, Entitlement};
use crate::error::ApiError;
use crate::state::AppState;
use crate::util;

/// A signed-in, enabled user.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user: UserRow,
    /// SHA-256 of the session token, to tell this session apart from the user's others.
    pub session: [u8; 32],
    /// What the user may do, as of this request.
    pub entitlement: Entitlement,
}

impl AuthUser {
    /// Effective capability flags (derived in hosted mode; see `entitlements`).
    pub fn caps(&self) -> Caps {
        self.entitlement.caps(&self.user)
    }

    /// The library items this user may see and act on (HOSTED §5.4).
    pub fn library_scope(&self, mode: Mode) -> Scope<'_> {
        if !mode.is_hosted() {
            Scope::ALL
        } else if self.user.is_admin() {
            Scope::own_and_shared(&self.user.id)
        } else {
            Scope::own(&self.user.id)
        }
    }

    /// The user's own `User` shape.
    pub fn to_api(&self) -> User {
        self.entitlement.user_api(&self.user)
    }
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        if let Some(existing) = parts.extensions.get::<AuthUser>() {
            return Ok(existing.clone());
        }
        let token =
            session::token_from_headers(&parts.headers).ok_or_else(ApiError::unauthorized)?;
        let hash = session::hash_token(token);
        let now = util::now_ms();
        let found = db::sessions::lookup(&state.db, &hash, now)
            .await?
            .ok_or_else(ApiError::unauthorized)?;
        if found.user.disabled {
            return Err(ApiError::unauthorized());
        }
        // Sliding expiry, written at most every few minutes.
        if now - found.last_used_at > session::TOUCH_INTERVAL_MS {
            let expires = now + session::lifetime_ms(state);
            db::sessions::touch(&state.db, &hash, &found.user.id, now, expires).await?;
        }
        let entitlement = entitlements::of(&state.db, state.config.mode, &found.user).await?;
        let auth = AuthUser {
            user: found.user,
            session: hash,
            entitlement,
        };
        parts.extensions.insert(auth.clone());
        Ok(auth)
    }
}

/// A signed-in admin; anyone else gets `403`.
#[derive(Debug, Clone)]
pub struct AdminUser(pub AuthUser);

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let auth = AuthUser::from_request_parts(parts, state).await?;
        if auth.user.is_admin() {
            Ok(AdminUser(auth))
        } else {
            Err(ApiError::forbidden("Only admins can do that."))
        }
    }
}
