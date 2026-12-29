//! Library browsing and management (PROTOCOL §2.6). Streaming lives in `api::stream`.
//!
//! Private mode: everyone may browse the one shared library. `canUpload` creates folders;
//! the creator/owner, `canManageLibrary` and admins rename, move, delete and convert
//! (ARCHITECTURE §6.1, §8).
//!
//! Production mode: every user has their own library (PRODUCTION §5.4). Every query is limited to
//! the caller's [`Scope`] in its SQL, so anybody else's ids answer `404`.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Body;
use crate::auth::AuthUser;
use crate::db;
use crate::db::Scope;
use crate::db::files::{FAILED, FileRow, PROCESSING};
use crate::db::folders::FolderRow;
use crate::error::{ApiError, ApiResult};
use crate::media::process::{self, Job};
use crate::media::{names, storage, subtitles};
use crate::room::protocol::present;
use crate::state::AppState;
use crate::util;

const SEARCH_LIMIT: i64 = 100;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/library", get(list))
        .route("/library/search", get(search))
        .route("/library/folders", get(all_folders))
        .route("/folders", post(create_folder))
        .route(
            "/folders/{id}",
            axum::routing::patch(update_folder).delete(delete_folder),
        )
        .route(
            "/files/{id}",
            get(show_file).patch(update_file).delete(delete_file),
        )
        .route("/files/{id}/convert", post(convert))
}

/// Owner (creator), `canManageLibrary` or admin.
pub(super) fn may_manage(auth: &AuthUser, owner: Option<&str>) -> bool {
    auth.caps().manage_library || owner == Some(auth.user.id.as_str())
}

fn validate_name(raw: &str) -> ApiResult<String> {
    names::validate_name(raw).map_err(ApiError::bad_request)
}

/// The caller's library scope.
pub(super) fn scope<'a>(state: &AppState, auth: &'a AuthUser) -> Scope<'a> {
    auth.library_scope(state.config.mode)
}

async fn load_folder(state: &AppState, auth: &AuthUser, id: &str) -> ApiResult<FolderRow> {
    db::folders::get_in(&state.db, id, scope(state, auth))
        .await?
        .ok_or_else(|| ApiError::not_found("This folder does not exist."))
}

/// A file in the caller's library.
pub(super) async fn load_file(state: &AppState, auth: &AuthUser, id: &str) -> ApiResult<FileRow> {
    db::files::get_in(&state.db, id, scope(state, auth))
        .await?
        .ok_or_else(|| ApiError::not_found("No such file."))
}

/// A target folder in the caller's library for a create/move/upload/download: `None`
/// (root) or an existing folder.
pub(super) async fn target_folder(
    state: &AppState,
    auth: &AuthUser,
    id: Option<&str>,
) -> ApiResult<()> {
    match id {
        Some(id) if !db::folders::exists_in(&state.db, id, scope(state, auth)).await? => {
            Err(ApiError::not_found("The target folder does not exist."))
        }
        _ => Ok(()),
    }
}

fn name_taken(e: &sqlx::Error) -> bool {
    db::users::is_unique_violation(e)
}

#[derive(Deserialize)]
struct ListQuery {
    folder: Option<String>,
}

async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    let scope = scope(&state, &auth);
    let folder = match q.folder.as_deref().filter(|f| !f.is_empty()) {
        Some(id) => Some(load_folder(&state, &auth, id).await?),
        None => None,
    };
    let fid = folder.as_ref().map(|f| f.id.as_str());
    let crumbs = async {
        match fid {
            Some(id) => db::folders::breadcrumbs(&state.db, id).await,
            None => Ok(Vec::new()),
        }
    };
    let (crumbs, folders, files) = tokio::try_join!(
        crumbs,
        db::folders::children(&state.db, fid, scope),
        db::files::in_folder(&state.db, fid, scope),
    )?;
    let api = |rows: &[FolderRow]| rows.iter().map(FolderRow::to_api).collect::<Vec<_>>();
    let files = db::files::api_many(&state.db, &files).await?;
    Ok(Json(json!({
        "folder": folder.as_ref().map(FolderRow::to_api),
        "breadcrumbs": api(&crumbs),
        "folders": api(&folders),
        "files": files,
    })))
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
    kind: Option<String>,
}

async fn search(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<Value>> {
    let query = q.q.trim();
    if query.chars().count() < 2 {
        return Err(ApiError::bad_request("Search for at least 2 characters."));
    }
    let kind = match q.kind.as_deref().filter(|k| !k.is_empty()) {
        None => None,
        Some(k @ ("video" | "audio")) => Some(k),
        Some(_) => return Err(ApiError::bad_request("Kind must be video or audio.")),
    };
    let rows =
        db::files::search(&state.db, query, kind, SEARCH_LIMIT, scope(&state, &auth)).await?;
    let files = db::files::api_many(&state.db, &rows).await?;
    Ok(Json(json!({ "files": files })))
}

async fn all_folders(State(state): State<AppState>, auth: AuthUser) -> ApiResult<Json<Value>> {
    let folders: Vec<_> = db::folders::all(&state.db, scope(&state, &auth))
        .await?
        .iter()
        .map(FolderRow::to_api)
        .collect();
    Ok(Json(json!({ "folders": folders })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateFolder {
    name: String,
    #[serde(default)]
    parent_id: Option<String>,
}

async fn create_folder(
    State(state): State<AppState>,
    auth: AuthUser,
    Body(req): Body<CreateFolder>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    if !auth.caps().upload {
        return Err(ApiError::forbidden(
            "You are not allowed to create folders.",
        ));
    }
    let name = validate_name(&req.name)?;
    let parent = req.parent_id.as_deref();
    target_folder(&state, &auth, parent).await?;
    let id = util::new_id();
    // Production: the folder belongs to its creator (PRODUCTION §9); private: the shared library.
    let owner = state
        .config
        .mode
        .is_production()
        .then_some(auth.user.id.as_str());
    let now = util::now_ms();
    match db::folders::insert(&state.db, &id, parent, &name, &auth.user.id, owner, now).await {
        Ok(()) => {}
        Err(e) if name_taken(&e) => {
            return Err(ApiError::conflict(
                "A folder with that name already exists here.",
            ));
        }
        Err(e) => return Err(e.into()),
    }
    state.events.folder(parent, owner);
    let folder = load_folder(&state, &auth, &id).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "folder": folder.to_api() })),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateFolder {
    name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    parent_id: Option<Option<String>>,
}

async fn update_folder(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Body(req): Body<UpdateFolder>,
) -> ApiResult<Json<Value>> {
    let folder = load_folder(&state, &auth, &id).await?;
    if !may_manage(&auth, folder.created_by.as_deref()) {
        return Err(ApiError::forbidden(
            "You are not allowed to change this folder.",
        ));
    }
    let name = match &req.name {
        Some(n) => validate_name(n)?,
        None => folder.name.clone(),
    };
    let parent = match req.parent_id {
        Some(p) => p,
        None => folder.parent_id.clone(),
    };
    if parent != folder.parent_id {
        target_folder(&state, &auth, parent.as_deref()).await?;
        let parents = db::folders::parent_map(&state.db).await?;
        if db::folders::creates_cycle(&id, parent.as_deref(), &parents) {
            return Err(ApiError::bad_request(
                "A folder cannot be moved into itself.",
            ));
        }
    }
    match db::folders::update(&state.db, &id, &name, parent.as_deref()).await {
        Ok(()) => {}
        Err(e) if name_taken(&e) => {
            return Err(ApiError::conflict(
                "A folder with that name already exists here.",
            ));
        }
        Err(e) => return Err(e.into()),
    }
    let owner = folder.owner_id.as_deref();
    state.events.folder(folder.parent_id.as_deref(), owner);
    if parent != folder.parent_id {
        state.events.folder(parent.as_deref(), owner);
    }
    let folder = load_folder(&state, &auth, &id).await?;
    Ok(Json(json!({ "folder": folder.to_api() })))
}

async fn delete_folder(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let folder = load_folder(&state, &auth, &id).await?;
    if !may_manage(&auth, folder.created_by.as_deref()) {
        return Err(ApiError::forbidden(
            "You are not allowed to delete this folder.",
        ));
    }
    // A folder's creator may only take their own content with it.
    if !auth.caps().manage_library
        && db::folders::subtree_has_foreign(&state.db, &id, &auth.user.id).await?
    {
        return Err(ApiError::forbidden(
            "This folder contains items owned by others.",
        ));
    }
    // Collect the blobs first: the rows disappear with the cascade.
    let doomed = db::folders::files_in_subtree(&state.db, &id).await?;
    let ids: Vec<&str> = doomed.iter().map(|f| f.id.as_str()).collect();
    let tracks = db::subtitles::blobs_of_files(&state.db, &ids).await?;
    db::folders::delete(&state.db, &id).await?;
    subtitles::remove_blobs(&state, &tracks).await;
    for f in &doomed {
        storage::remove_file_data(&state.config, &f.id, &f.storage_path).await;
        state
            .events
            .file_removed(&f.id, f.folder_id.as_deref(), f.owner_id.as_deref());
    }
    state
        .events
        .folder(folder.parent_id.as_deref(), folder.owner_id.as_deref());
    Ok(StatusCode::NO_CONTENT)
}

async fn show_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let file = load_file(&state, &auth, &id).await?;
    Ok(Json(json!({ "file": file.api(&state.db).await? })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateFile {
    name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    folder_id: Option<Option<String>>,
}

pub(super) fn require_file_rights(auth: &AuthUser, file: &FileRow) -> ApiResult<()> {
    if may_manage(auth, file.owner_id.as_deref()) {
        Ok(())
    } else {
        Err(ApiError::forbidden(
            "You are not allowed to change this file.",
        ))
    }
}

async fn update_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
    Body(req): Body<UpdateFile>,
) -> ApiResult<Json<Value>> {
    let file = load_file(&state, &auth, &id).await?;
    require_file_rights(&auth, &file)?;
    let name = match &req.name {
        Some(n) => validate_name(n)?,
        None => file.name.clone(),
    };
    let folder = match req.folder_id {
        Some(f) => f,
        None => file.folder_id.clone(),
    };
    if folder != file.folder_id {
        target_folder(&state, &auth, folder.as_deref()).await?;
    }
    db::files::update_place(&state.db, &id, &name, folder.as_deref()).await?;
    let updated = load_file(&state, &auth, &id).await?;
    if folder != file.folder_id {
        // Listings of the old folder drop it; the `file` event adds it to the new one.
        state.events.file_removed(
            &file.id,
            file.folder_id.as_deref(),
            file.owner_id.as_deref(),
        );
    }
    let api = updated.api(&state.db).await?;
    state.events.file(&api);
    Ok(Json(json!({ "file": api })))
}

async fn delete_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let file = load_file(&state, &auth, &id).await?;
    require_file_rights(&auth, &file)?;
    let tracks = db::subtitles::blobs_of_files(&state.db, &[id.as_str()]).await?;
    db::files::delete(&state.db, &id).await?;
    // Rooms that queued this file keep their entries; players report the missing media.
    storage::remove_file_data(&state.config, &file.id, &file.storage_path).await;
    subtitles::remove_blobs(&state, &tracks).await;
    state.events.file_removed(
        &file.id,
        file.folder_id.as_deref(),
        file.owner_id.as_deref(),
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn convert(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let file = load_file(&state, &auth, &id).await?;
    require_file_rights(&auth, &file)?;
    match file.status.as_str() {
        PROCESSING => return Err(ApiError::conflict("This file is already being processed.")),
        FAILED => return Err(ApiError::bad_request("This file could not be processed.")),
        _ => {}
    }
    if !db::files::begin_convert(&state.db, &id).await? {
        return Err(ApiError::conflict("This file is already being processed."));
    }
    // Announce `processing` before the job can possibly announce its result.
    let file = load_file(&state, &auth, &id).await?;
    let api = file.api(&state.db).await?;
    state.events.file(&api);
    process::enqueue(&state, id, Job::Convert);
    Ok((StatusCode::ACCEPTED, Json(json!({ "file": api }))))
}
