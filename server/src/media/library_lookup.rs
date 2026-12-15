//! The single seam between the room core and the media library: turning a `fileId` from
//! `queue.add` into playable media metadata.

use sqlx::SqlitePool;

use crate::room::protocol::MediaKind;

/// What the room needs to know about a `ready` library file.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryMedia {
    pub id: String,
    pub kind: MediaKind,
    pub title: String,
    /// `"/api/files/{id}/thumb?v=…"` or `None`.
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
}

/// Looks up a library file that is `ready` to stream. `Ok(None)` means "no such playable
/// file" and is reported to the client as `not_found`.
// TODO(library): query the `files` table (status = 'ready') once migration 0002 adds it.
pub async fn ready_file(_db: &SqlitePool, _file_id: &str) -> sqlx::Result<Option<LibraryMedia>> {
    Ok(None)
}
