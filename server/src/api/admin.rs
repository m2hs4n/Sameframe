//! `/admin/*` (PROTOCOL §2.3). Every handler requires the `admin` role.

use std::path::Path as FsPath;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::process::Command;

use super::Body;
use crate::auth::{
    AdminUser, password, validate_display_name, validate_password, validate_username,
};
use crate::db;
use crate::db::users::{Caps, NewUser};
use crate::error::{ApiError, ApiResult};
use crate::room::actor::SessionFilter;
use crate::room::protocol::KickReason;
use crate::state::AppState;
use crate::util;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin/users", get(list_users).post(create_user))
        .route("/admin/users/{id}", patch(update_user).delete(delete_user))
        .route("/admin/invites", get(list_invites).post(create_invite))
        .route("/admin/invites/{code}", delete(delete_invite))
        .route("/admin/stats", get(stats))
}

fn parse_role(role: &str) -> ApiResult<&'static str> {
    match role {
        "admin" => Ok("admin"),
        "user" => Ok("user"),
        _ => Err(ApiError::bad_request("Role must be admin or user.")),
    }
}

async fn list_users(State(state): State<AppState>, _: AdminUser) -> ApiResult<Json<Value>> {
    let users: Vec<_> = db::users::list(&state.db)
        .await?
        .iter()
        .map(|u| u.to_api())
        .collect();
    Ok(Json(json!({ "users": users })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateUser {
    username: String,
    password: String,
    display_name: Option<String>,
    role: Option<String>,
    can_create_rooms: Option<bool>,
    can_upload: Option<bool>,
    can_download: Option<bool>,
    can_manage_library: Option<bool>,
}

async fn create_user(
    State(state): State<AppState>,
    _: AdminUser,
    Body(req): Body<CreateUser>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let username = req.username.trim();
    validate_username(username)?;
    validate_password(&req.password)?;
    let display_name = match req.display_name.as_deref() {
        Some(d) if !d.trim().is_empty() => validate_display_name(d)?,
        _ => username.to_owned(),
    };
    let role = parse_role(req.role.as_deref().unwrap_or("user"))?;
    let caps = Caps {
        create_rooms: req.can_create_rooms.unwrap_or(true),
        upload: req.can_upload.unwrap_or(false),
        download: req.can_download.unwrap_or(false),
        manage_library: req.can_manage_library.unwrap_or(false),
    };
    let hash = password::hash(req.password).await?;
    let color = db::users::pick_avatar_color();
    let new = NewUser {
        username,
        display_name: &display_name,
        password_hash: &hash,
        role,
        caps,
        avatar_color: &color,
    };
    match db::users::insert(&state.db, &util::new_id(), &new, util::now_ms()).await {
        Ok(u) => Ok((StatusCode::CREATED, Json(json!({ "user": u.to_api() })))),
        Err(e) if db::users::is_unique_violation(&e) => {
            Err(ApiError::conflict("That username is taken."))
        }
        Err(e) => Err(e.into()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateUser {
    display_name: Option<String>,
    role: Option<String>,
    can_create_rooms: Option<bool>,
    can_upload: Option<bool>,
    can_download: Option<bool>,
    can_manage_library: Option<bool>,
    disabled: Option<bool>,
    password: Option<String>,
}

/// Refuses to leave the server without an active admin.
async fn ensure_not_last_admin(state: &AppState, target: &db::users::UserRow) -> ApiResult<()> {
    if target.is_admin()
        && !target.disabled
        && db::users::count_active_admins(&state.db).await? <= 1
    {
        return Err(ApiError::conflict("The last admin cannot be removed."));
    }
    Ok(())
}

async fn update_user(
    State(state): State<AppState>,
    AdminUser(me): AdminUser,
    Path(id): Path<String>,
    Body(req): Body<UpdateUser>,
) -> ApiResult<Json<Value>> {
    let mut user = db::users::get(&state.db, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such user."))?;
    let is_self = user.id == me.user.id;
    let before = user.clone();

    if let Some(n) = &req.display_name {
        user.display_name = validate_display_name(n)?;
    }
    if let Some(r) = &req.role {
        user.role = parse_role(r)?.to_owned();
    }
    if let Some(v) = req.can_create_rooms {
        user.can_create_rooms = v;
    }
    if let Some(v) = req.can_upload {
        user.can_upload = v;
    }
    if let Some(v) = req.can_download {
        user.can_download = v;
    }
    if let Some(v) = req.can_manage_library {
        user.can_manage_library = v;
    }
    if let Some(v) = req.disabled {
        user.disabled = v;
    }

    let demoted = before.is_admin() && !user.is_admin();
    let disabled = !before.disabled && user.disabled;
    if is_self && demoted {
        return Err(ApiError::bad_request(
            "You cannot remove your own admin role.",
        ));
    }
    if is_self && disabled {
        return Err(ApiError::bad_request(
            "You cannot disable your own account.",
        ));
    }
    if demoted || disabled {
        ensure_not_last_admin(&state, &before).await?;
    }
    let password_changed = match req.password {
        Some(p) => {
            validate_password(&p)?;
            user.password_hash = password::hash(p).await?;
            true
        }
        None => false,
    };

    db::users::update(&state.db, &user).await?;

    if disabled {
        db::sessions::delete_for_user(&state.db, &user.id, None).await?;
        state
            .rooms
            .end_sessions(&user.id, SessionFilter::All, KickReason::AccountDisabled)
            .await;
    } else if password_changed {
        // Changing your own password here keeps the session you are using.
        let keep = is_self.then_some(me.session);
        db::sessions::delete_for_user(&state.db, &user.id, keep.as_ref()).await?;
        let filter = keep.map_or(SessionFilter::All, SessionFilter::Except);
        state
            .rooms
            .end_sessions(&user.id, filter, KickReason::SignedOut)
            .await;
    }
    if before.brief() != user.brief() {
        state.rooms.user_updated(user.brief()).await;
    }
    Ok(Json(json!({ "user": user.to_api() })))
}

async fn delete_user(
    State(state): State<AppState>,
    AdminUser(me): AdminUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let user = db::users::get(&state.db, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such user."))?;
    if user.id == me.user.id {
        return Err(ApiError::bad_request("You cannot delete your own account."));
    }
    ensure_not_last_admin(&state, &user).await?;
    let owned = db::rooms::owned_ids(&state.db, &user.id).await?;
    db::users::delete(&state.db, &user.id).await?;
    for room in owned {
        state.rooms.room_deleted(&room).await;
    }
    state
        .rooms
        .end_sessions(&user.id, SessionFilter::All, KickReason::AccountDisabled)
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_invites(State(state): State<AppState>, _: AdminUser) -> ApiResult<Json<Value>> {
    let invites = db::invites::list(&state.db).await?;
    Ok(Json(json!({ "invites": invites })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateInvite {
    max_uses: Option<i64>,
    expires_in_hours: Option<f64>,
    can_create_rooms: Option<bool>,
    can_upload: Option<bool>,
    can_download: Option<bool>,
    can_manage_library: Option<bool>,
}

async fn create_invite(
    State(state): State<AppState>,
    AdminUser(me): AdminUser,
    Body(req): Body<CreateInvite>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let max_uses = req.max_uses.unwrap_or(1);
    if !(1..=1000).contains(&max_uses) {
        return Err(ApiError::bad_request("Uses must be between 1 and 1000."));
    }
    let hours = req.expires_in_hours.unwrap_or(168.0);
    if !hours.is_finite() || hours <= 0.0 || hours > 24.0 * 366.0 {
        return Err(ApiError::bad_request(
            "Expiry must be between 1 hour and 1 year.",
        ));
    }
    let caps = Caps {
        create_rooms: req.can_create_rooms.unwrap_or(true),
        upload: req.can_upload.unwrap_or(false),
        download: req.can_download.unwrap_or(false),
        manage_library: req.can_manage_library.unwrap_or(false),
    };
    let now = util::now_ms();
    let expires_at = now + (hours * 3_600_000.0) as i64;
    let invite = db::invites::insert(
        &state.db,
        &util::random_id(22),
        &me.user.id,
        caps,
        max_uses,
        expires_at,
        now,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "invite": invite }))))
}

async fn delete_invite(
    State(state): State<AppState>,
    _: AdminUser,
    Path(code): Path<String>,
) -> ApiResult<StatusCode> {
    if db::invites::delete(&state.db, &code).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("No such invite."))
    }
}

async fn stats(State(state): State<AppState>, _: AdminUser) -> ApiResult<Json<Value>> {
    let users = db::users::count(&state.db).await?;
    let rooms = db::rooms::count(&state.db).await?;
    // TODO(library): count files and sum their sizes once the files table exists.
    let (files, library_bytes) = (0i64, 0i64);
    let (free, total) = disk_space(&state.config.data_dir).unzip();
    let (ffmpeg, ytdlp) = tokio::join!(
        tool_version("ffmpeg", "-version"),
        tool_version("yt-dlp", "--version")
    );
    Ok(Json(json!({
        "users": users,
        "rooms": rooms,
        "files": files,
        "libraryBytes": library_bytes,
        "diskFreeBytes": free,
        "diskTotalBytes": total,
        "version": env!("CARGO_PKG_VERSION"),
        "ffmpegVersion": ffmpeg,
        "ytdlpVersion": ytdlp,
    })))
}

/// `(free, total)` bytes of the filesystem holding `path`.
fn disk_space(path: &FsPath) -> Option<(u64, u64)> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut st = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `c` is a valid NUL-terminated path and `st` is a properly sized out-buffer
    // that statvfs fully initialises when it returns 0.
    let st = unsafe {
        if libc::statvfs(c.as_ptr(), st.as_mut_ptr()) != 0 {
            return None;
        }
        st.assume_init()
    };
    let frsize = st.f_frsize as u64;
    Some((st.f_bavail as u64 * frsize, st.f_blocks as u64 * frsize))
}

/// Version string of an external tool, or `None` if it is missing or misbehaves.
async fn tool_version(bin: &str, flag: &str) -> Option<String> {
    let run = Command::new(bin).arg(flag).kill_on_drop(true).output();
    let out = tokio::time::timeout(Duration::from_secs(5), run)
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_version(bin, &String::from_utf8_lossy(&out.stdout))
}

fn parse_version(bin: &str, stdout: &str) -> Option<String> {
    let first = stdout.lines().next()?.trim();
    let v = match first.strip_prefix(&format!("{bin} version ")) {
        Some(rest) => rest.split_whitespace().next()?,
        None => first,
    };
    (!v.is_empty()).then(|| v.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(
            parse_version(
                "ffmpeg",
                "ffmpeg version 6.1.1-3ubuntu5 Copyright (c) 2000\nmore"
            ),
            Some("6.1.1-3ubuntu5".into())
        );
        assert_eq!(
            parse_version("yt-dlp", "2025.01.15\n"),
            Some("2025.01.15".into())
        );
        assert_eq!(parse_version("yt-dlp", ""), None);
    }

    #[test]
    fn disk_space_of_tmp() {
        let (free, total) = disk_space(&std::env::temp_dir()).unwrap();
        assert!(total > 0 && free <= total);
    }
}
