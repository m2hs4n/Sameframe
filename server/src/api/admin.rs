//! `/admin/*` (PROTOCOL §2.3). Every handler requires the `admin` role.

use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Body;
use crate::auth::{
    AdminUser, password, validate_display_name, validate_email, validate_password,
    validate_username,
};
use crate::db;
use crate::db::users::{AdminPatch, Caps, NewUser, User, UserRow};
use crate::entitlements::{self, Subscription};
use crate::error::{ApiError, ApiResult};
use crate::exec;
use crate::media::{storage, subtitles};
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

/// A user as admins see it (PRODUCTION §10.4): `User` + subscription + storage used.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserView {
    #[serde(flatten)]
    pub user: User,
    pub subscription: Option<Subscription>,
    pub storage_bytes: i64,
}

/// The admin view of one user.
pub async fn admin_user_view(state: &AppState, u: &UserRow) -> ApiResult<AdminUserView> {
    let ent = entitlements::of(&state.db, state.config.mode, u).await?;
    let storage_bytes = entitlements::storage_used(&state.db, &state.downloads, &u.id).await?;
    Ok(AdminUserView {
        user: ent.user_api(u),
        subscription: ent.subscription,
        storage_bytes,
    })
}

async fn list_users(State(state): State<AppState>, _: AdminUser) -> ApiResult<Json<Value>> {
    let rows = db::users::list(&state.db).await?;
    // Three queries for the whole list, never one per user.
    let mut ents = entitlements::of_many(&state.db, state.config.mode, &rows).await?;
    let storage = entitlements::storage_used_by_all(&state.db, &state.downloads).await?;
    let users: Vec<_> = rows
        .iter()
        .map(|u| {
            let ent = ents
                .remove(&u.id)
                .unwrap_or_else(entitlements::Entitlement::unlimited);
            AdminUserView {
                user: ent.user_api(u),
                subscription: ent.subscription,
                storage_bytes: storage.get(&u.id).copied().unwrap_or(0),
            }
        })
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
    email: Option<String>,
}

async fn create_user(
    State(state): State<AppState>,
    _: AdminUser,
    Body(req): Body<CreateUser>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let username = req.username.trim();
    validate_username(username)?;
    validate_password(&req.password, state.config.password_min_length)?;
    let display_name = match req.display_name.as_deref() {
        Some(d) if !d.trim().is_empty() => validate_display_name(d)?,
        _ => username.to_owned(),
    };
    let role = parse_role(req.role.as_deref().unwrap_or("user"))?;
    let email = match req.email.as_deref() {
        Some(e) if !e.trim().is_empty() => Some(validate_email(e)?),
        _ => None,
    };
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
        email: email.as_deref(),
    };
    match db::users::insert(&state.db, &util::new_id(), &new, util::now_ms()).await {
        Ok(u) => Ok((
            StatusCode::CREATED,
            Json(json!({ "user": admin_user_view(&state, &u).await? })),
        )),
        Err(e) if db::users::is_email_violation(&e) => Err(ApiError::conflict(
            "That e-mail address is already registered.",
        )
        .with_field("email")),
        Err(e) if db::users::is_unique_violation(&e) => {
            Err(ApiError::conflict("That username is taken.").with_field("username"))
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
    /// `null` clears it (private mode only; accounts in production mode always have one).
    #[serde(default, deserialize_with = "crate::room::protocol::present")]
    email: Option<Option<String>>,
}

/// Refuses to leave the server without an active admin.
pub(super) async fn ensure_not_last_admin(
    state: &AppState,
    target: &db::users::UserRow,
) -> ApiResult<()> {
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
    let not_found = || ApiError::not_found("No such user.");
    let before = db::users::get(&state.db, &id)
        .await?
        .ok_or_else(not_found)?;
    let is_self = before.id == me.user.id;

    let display_name = req
        .display_name
        .as_deref()
        .map(validate_display_name)
        .transpose()?;
    let role = req.role.as_deref().map(parse_role).transpose()?;

    let demoted = before.is_admin() && role.is_some_and(|r| r != "admin");
    let disabled = !before.disabled && req.disabled == Some(true);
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
    let password_hash = match req.password {
        Some(p) => {
            validate_password(&p, state.config.password_min_length)?;
            Some(password::hash(p).await?)
        }
        None => None,
    };
    let password_changed = password_hash.is_some();
    if let Some(email) = &req.email {
        set_email(&state, &before.id, email.as_deref()).await?;
    }

    // Only the fields present in the request are written (no stale full-row write-back).
    let patch = AdminPatch {
        display_name: display_name.as_deref(),
        role,
        can_create_rooms: req.can_create_rooms,
        can_upload: req.can_upload,
        can_download: req.can_download,
        can_manage_library: req.can_manage_library,
        disabled: req.disabled,
        password_hash: password_hash.as_deref(),
    };
    let user = db::users::update_admin(&state.db, &before.id, &patch)
        .await?
        .ok_or_else(not_found)?;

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
    Ok(Json(
        json!({ "user": admin_user_view(&state, &user).await? }),
    ))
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
    delete_account(&state, &user).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Validates and stores a new e-mail address (`None` clears it, private mode only):
/// `400` when invalid, `409` when somebody else has it.
pub(super) async fn set_email(
    state: &AppState,
    user_id: &str,
    email: Option<&str>,
) -> ApiResult<()> {
    let email = match email.map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) => Some(validate_email(e)?),
        None if state.config.mode.is_production() => {
            return Err(ApiError::bad_request(
                "Accounts on this server need an e-mail address.",
            ));
        }
        None => None,
    };
    match db::users::set_email(&state.db, user_id, email.as_deref()).await {
        Ok(_) => Ok(()),
        Err(e) if db::users::is_unique_violation(&e) => Err(ApiError::conflict(
            "That e-mail address is already registered.",
        )
        .with_field("email")),
        Err(e) => Err(e.into()),
    }
}

/// Deletes an account (PRODUCTION §3.1): their rooms, sessions and, in production mode, their
/// library files, folders, uploads and downloads, from the database and from disk. Private
/// mode keeps their files in the shared library, as before.
pub(super) async fn delete_account(state: &AppState, user: &UserRow) -> ApiResult<()> {
    let owned = db::rooms::owned_ids(&state.db, &user.id).await?;
    let mut doomed = Vec::new();
    let mut tracks = Vec::new();
    let mut uploads = Vec::new();
    if state.config.mode.is_production() {
        // Stop their downloads first so no worker adds a file afterwards.
        for id in db::downloads::active_ids_of(&state.db, &user.id).await? {
            db::downloads::cancel(&state.db, &id, util::now_ms()).await?;
            state.downloads.cancel(&id);
        }
        db::downloads::delete_for_user(&state.db, &user.id).await?;
        uploads = db::uploads::ids_of_user(&state.db, &user.id).await?;
        doomed = db::files::owned_by(&state.db, &user.id).await?;
        let ids: Vec<&str> = doomed.iter().map(|f| f.id.as_str()).collect();
        tracks = db::subtitles::blobs_of_files(&state.db, &ids).await?;
        // Files would otherwise outlive the user as shared ones (`ON DELETE SET NULL`);
        // their folders go with the user (`ON DELETE CASCADE`).
        db::files::delete_owned_by(&state.db, &user.id).await?;
    }
    db::users::delete(&state.db, &user.id).await?;
    for f in &doomed {
        storage::remove_file_data(&state.config, &f.id, &f.storage_path).await;
    }
    subtitles::remove_blobs(state, &tracks).await;
    for id in &uploads {
        storage::remove_quietly(&storage::tmp_path(&state.config, &format!("upload-{id}"))).await;
    }
    for room in owned {
        state.rooms.room_deleted(&room).await;
    }
    state
        .rooms
        .end_sessions(&user.id, SessionFilter::All, KickReason::AccountDisabled)
        .await;
    Ok(())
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
    let now = util::now_ms();
    let users = db::users::count(&state.db).await?;
    let guests = db::users::count_guests(&state.db).await?;
    let subscribers = db::subscriptions::count_active(&state.db, now).await?;
    let pending_orders = db::orders::count_pending(&state.db).await?;
    let revenue = db::orders::revenue(&state.db, now - 30 * crate::billing::DAY_MS).await?;
    let rooms = db::rooms::count(&state.db).await?;
    let (files, library_bytes) = db::files::totals(&state.db).await?;
    let (free, total) = util::disk_space(&state.config.data_dir).unzip();
    let ToolVersions { ffmpeg, ytdlp } = tool_versions(&state).await;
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
        "mode": state.config.mode,
        "publicUrl": state.config.public_origin.is_some(),
        "subscribers": subscribers,
        "pendingOrders": pending_orders,
        "guests": guests,
        "revenue": revenue,
    })))
}

/// How long the versions of the external tools are remembered: the admin page polls
/// `/admin/stats`, and every look starts two processes.
const TOOL_VERSIONS_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Clone)]
struct ToolVersions {
    ffmpeg: Option<String>,
    ytdlp: Option<String>,
}

/// The last look at the external tools and when it was taken.
#[derive(Default)]
pub struct ToolVersionCache(tokio::sync::Mutex<Option<(Instant, ToolVersions)>>);

/// The tools' versions, looked up at most once per [`TOOL_VERSIONS_TTL`]; concurrent callers
/// wait for the same look.
async fn tool_versions(state: &AppState) -> ToolVersions {
    let mut cached = state.tool_versions.0.lock().await;
    if let Some((at, v)) = &*cached
        && at.elapsed() < TOOL_VERSIONS_TTL
    {
        return v.clone();
    }
    let (ffmpeg, ytdlp) = tokio::join!(
        tool_version(state, &state.config.ffmpeg_bin, "ffmpeg", "-version"),
        tool_version(state, &state.config.ytdlp_bin, "yt-dlp", "--version")
    );
    let v = ToolVersions { ffmpeg, ytdlp };
    *cached = Some((Instant::now(), v.clone()));
    v
}

/// Version string of an external tool, or `None` if it is missing or misbehaves.
async fn tool_version(state: &AppState, bin: &str, name: &str, flag: &str) -> Option<String> {
    let mut cmd = exec::command(bin);
    cmd.arg(flag);
    let out = exec::run(cmd, Duration::from_secs(5), &state.shutdown)
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_version(name, &String::from_utf8_lossy(&out.stdout))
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
}
