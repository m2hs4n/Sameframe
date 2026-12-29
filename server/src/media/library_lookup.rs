//! The single seam between the room core and the media library: turning a `fileId` from
//! `queue.add` into playable media metadata.

use sqlx::SqlitePool;

use crate::db::{self, Scope};
use crate::media::names;
use crate::room::protocol::{MediaKind, Subtitle};

/// What the room needs to know about a `ready` library file.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryMedia {
    pub id: String,
    pub kind: MediaKind,
    pub title: String,
    /// `"/api/files/{id}/thumb?v=…"` or `None`.
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    pub subtitles: Vec<Subtitle>,
}

/// Looks up a library file in `scope` (the adder's library) that is `ready` to stream.
/// `Ok(None)` means "no such playable file" and is reported to the client as `not_found`.
pub async fn ready_file(
    db: &SqlitePool,
    file_id: &str,
    scope: Scope<'_>,
) -> sqlx::Result<Option<LibraryMedia>> {
    let Some(f) = db::files::get_in(db, file_id, scope)
        .await?
        .filter(|f| f.status == db::files::READY)
    else {
        return Ok(None);
    };
    let subtitles = db::subtitles::for_file(db, &f.id).await?;
    Ok(Some(LibraryMedia {
        kind: if f.kind == "audio" {
            MediaKind::Audio
        } else {
            MediaKind::Video
        },
        title: names::stem(&f.name).to_owned(),
        thumbnail: f.thumbnail_url(),
        duration: f.duration,
        subtitles,
        id: f.id,
    }))
}
