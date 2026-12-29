//! `folders` table.

use std::collections::HashMap;

use serde::Serialize;
use sqlx::{FromRow, SqlitePool};

use super::{Scope, bind_scope, scope_sql};
use crate::room::protocol::UserRef;

/// A folder joined with its creator's display data.
#[derive(Debug, Clone, FromRow)]
pub struct FolderRow {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub created_by: Option<String>,
    pub created_at: i64,
    /// `None` = the shared library (private mode, or left from it).
    pub owner_id: Option<String>,
    pub creator_name: Option<String>,
    pub creator_color: Option<String>,
}

/// The `Folder` wire type.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub created_by: Option<UserRef>,
    pub created_at: i64,
}

impl FolderRow {
    pub fn to_api(&self) -> Folder {
        Folder {
            id: self.id.clone(),
            parent_id: self.parent_id.clone(),
            name: self.name.clone(),
            created_by: user_ref(&self.created_by, &self.creator_name, &self.creator_color),
            created_at: self.created_at,
        }
    }
}

/// A `UserRef` from a nullable `LEFT JOIN users`.
pub(super) fn user_ref(
    id: &Option<String>,
    name: &Option<String>,
    color: &Option<String>,
) -> Option<UserRef> {
    match (id, name, color) {
        (Some(id), Some(name), Some(color)) => Some(UserRef {
            id: id.clone(),
            name: name.clone(),
            avatar_color: color.clone(),
            guest: false,
        }),
        _ => None,
    }
}

const SELECT: &str = "SELECT f.id, f.parent_id, f.name, f.created_by, f.created_at, f.owner_id,
        u.display_name AS creator_name, u.avatar_color AS creator_color
    FROM folders f LEFT JOIN users u ON u.id = f.created_by";

/// Recursive CTE `sub(id)`: the folder bound first and all its descendants.
const SUBTREE: &str = "WITH RECURSIVE sub(id) AS (
        SELECT ? UNION ALL SELECT f.id FROM folders f JOIN sub ON f.parent_id = sub.id)";

/// A folder in `scope`; anybody else's does not exist.
pub async fn get_in(
    db: &SqlitePool,
    id: &str,
    scope: Scope<'_>,
) -> sqlx::Result<Option<FolderRow>> {
    let sql = format!("{SELECT} WHERE f.id = ? AND {}", scope_sql("f"));
    let q = sqlx::query_as(&sql).bind(id);
    bind_scope!(q, scope).fetch_optional(db).await
}

/// Any folder, whoever owns it (internal use).
pub async fn exists(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM folders WHERE id = ?)")
        .bind(id)
        .fetch_one(db)
        .await
}

/// Whether a folder exists in `scope`.
pub async fn exists_in(db: &SqlitePool, id: &str, scope: Scope<'_>) -> sqlx::Result<bool> {
    let sql = format!(
        "SELECT EXISTS (SELECT 1 FROM folders f WHERE f.id = ? AND {})",
        scope_sql("f")
    );
    let q = sqlx::query_scalar(&sql).bind(id);
    bind_scope!(q, scope).fetch_one(db).await
}

/// Direct children in `scope` of `parent` (None = root), by name.
pub async fn children(
    db: &SqlitePool,
    parent: Option<&str>,
    scope: Scope<'_>,
) -> sqlx::Result<Vec<FolderRow>> {
    let sql = format!(
        "{SELECT} WHERE f.parent_id IS ? AND {} ORDER BY f.name COLLATE NOCASE",
        scope_sql("f")
    );
    let q = sqlx::query_as(&sql).bind(parent);
    bind_scope!(q, scope).fetch_all(db).await
}

/// Every folder in `scope`, by name.
pub async fn all(db: &SqlitePool, scope: Scope<'_>) -> sqlx::Result<Vec<FolderRow>> {
    let sql = format!(
        "{SELECT} WHERE {} ORDER BY f.name COLLATE NOCASE",
        scope_sql("f")
    );
    let q = sqlx::query_as(&sql);
    bind_scope!(q, scope).fetch_all(db).await
}

/// The path from the root down to `id` (inclusive).
pub async fn breadcrumbs(db: &SqlitePool, id: &str) -> sqlx::Result<Vec<FolderRow>> {
    sqlx::query_as(&format!(
        "WITH RECURSIVE chain(id, depth) AS (
             SELECT ?, 0
             UNION ALL
             SELECT p.parent_id, c.depth + 1 FROM folders p JOIN chain c ON p.id = c.id
             WHERE p.parent_id IS NOT NULL AND c.depth < 256)
         {SELECT} JOIN chain c ON c.id = f.id ORDER BY c.depth DESC"
    ))
    .bind(id)
    .fetch_all(db)
    .await
}

/// `id → parent_id` for every folder (for cycle checks).
pub async fn parent_map(db: &SqlitePool) -> sqlx::Result<HashMap<String, Option<String>>> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as("SELECT id, parent_id FROM folders")
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().collect())
}

/// Whether moving `folder` under `new_parent` would put it inside itself.
pub fn creates_cycle(
    folder: &str,
    new_parent: Option<&str>,
    parents: &HashMap<String, Option<String>>,
) -> bool {
    let mut cur = new_parent;
    // Bounded walk: a corrupt map can never loop forever.
    for _ in 0..=parents.len() {
        match cur {
            None => return false,
            Some(id) if id == folder => return true,
            Some(id) => cur = parents.get(id).and_then(|p| p.as_deref()),
        }
    }
    true
}

/// Inserts a folder (`owner_id` `None` = the shared library). A sibling with the same name
/// and owner surfaces as a unique violation.
pub async fn insert(
    db: &SqlitePool,
    id: &str,
    parent_id: Option<&str>,
    name: &str,
    created_by: &str,
    owner_id: Option<&str>,
    now: i64,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO folders (id, parent_id, name, created_by, owner_id, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(parent_id)
    .bind(name)
    .bind(created_by)
    .bind(owner_id)
    .bind(now)
    .execute(db)
    .await
    .map(|_| ())
}

pub async fn update(
    db: &SqlitePool,
    id: &str,
    name: &str,
    parent_id: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query("UPDATE folders SET name = ?, parent_id = ? WHERE id = ?")
        .bind(name)
        .bind(parent_id)
        .bind(id)
        .execute(db)
        .await
        .map(|_| ())
}

/// Whether the subtree of `id` holds a folder or file not owned by `user_id`.
pub async fn subtree_has_foreign(db: &SqlitePool, id: &str, user_id: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar(&format!(
        "{SUBTREE} SELECT EXISTS (
             SELECT 1 FROM folders WHERE id IN (SELECT id FROM sub) AND created_by IS NOT ?
             UNION ALL
             SELECT 1 FROM files WHERE folder_id IN (SELECT id FROM sub) AND owner_id IS NOT ?)"
    ))
    .bind(id)
    .bind(user_id)
    .bind(user_id)
    .fetch_one(db)
    .await
}

/// A file about to disappear with its folder: enough to clean up and notify.
#[derive(Debug, Clone, FromRow)]
pub struct DoomedFile {
    pub id: String,
    pub folder_id: Option<String>,
    pub storage_path: String,
    pub owner_id: Option<String>,
}

/// Files anywhere below `id`.
pub async fn files_in_subtree(db: &SqlitePool, id: &str) -> sqlx::Result<Vec<DoomedFile>> {
    sqlx::query_as(&format!(
        "{SUBTREE} SELECT id, folder_id, storage_path, owner_id FROM files
         WHERE folder_id IN (SELECT id FROM sub)"
    ))
    .bind(id)
    .fetch_all(db)
    .await
}

/// Deletes the folder; subfolders and files go with it (`ON DELETE CASCADE`).
pub async fn delete(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("DELETE FROM folders WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_detection() {
        // a ─ b ─ c,  d (root)
        let parents: HashMap<String, Option<String>> =
            [("a", None), ("b", Some("a")), ("c", Some("b")), ("d", None)]
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.map(str::to_owned)))
                .collect();
        assert!(creates_cycle("a", Some("a"), &parents));
        assert!(creates_cycle("a", Some("c"), &parents));
        assert!(creates_cycle("b", Some("c"), &parents));
        assert!(!creates_cycle("c", Some("a"), &parents));
        assert!(!creates_cycle("a", Some("d"), &parents));
        assert!(!creates_cycle("a", None, &parents));
        assert!(!creates_cycle("b", Some("unknown"), &parents));

        // A corrupt map with a loop that does not involve the folder terminates.
        let mut corrupt = parents.clone();
        corrupt.insert("x".into(), Some("y".into()));
        corrupt.insert("y".into(), Some("x".into()));
        assert!(creates_cycle("a", Some("x"), &corrupt));
    }
}
