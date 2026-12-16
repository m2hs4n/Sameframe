//! Where library data lives on disk. Files are stored under their generated id, never under
//! a user-supplied name, so path traversal is impossible by construction.
//!
//! ```text
//! <data>/media/ab/abcdef….mp4     library blobs (the `files.storage_path` is relative)
//! <data>/thumbs/ab/abcdef….webp   thumbnails
//! <data>/tmp/                     uploads/downloads in progress, processing outputs
//! ```

use std::io;
use std::path::{Path, PathBuf};

use crate::config::Config;

fn shard(id: &str) -> &str {
    id.get(..2).unwrap_or("__")
}

/// `media/ab/<id>.<ext>`, relative to the data dir.
pub fn blob_rel(id: &str, ext: &str) -> String {
    format!("media/{}/{id}.{ext}", shard(id))
}

pub fn blob_path(config: &Config, rel: &str) -> PathBuf {
    config.data_dir.join(rel)
}

pub fn thumb_path(config: &Config, id: &str) -> PathBuf {
    config
        .thumbs_dir()
        .join(shard(id))
        .join(format!("{id}.webp"))
}

/// A scratch path in `<data>/tmp`, e.g. `tmp/upload-<id>`.
pub fn tmp_path(config: &Config, name: &str) -> PathBuf {
    config.tmp_dir().join(name)
}

pub async fn ensure_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(dir) => tokio::fs::create_dir_all(dir).await,
        None => Ok(()),
    }
}

/// Shown when an upload or download would eat into the free-space floor.
pub const DISK_FULL: &str = "The server is running out of disk space.";

/// Free bytes on `path`'s filesystem above the configured floor (`Config::min_free_bytes`);
/// `None` if the filesystem cannot be queried.
pub fn headroom(config: &Config, path: &Path) -> Option<u64> {
    let (free, total) = crate::util::disk_space(path)?;
    Some(free.saturating_sub(config.min_free_bytes(total)))
}

/// Removes a file, ignoring "not found"; other errors are logged.
pub async fn remove_quietly(path: &Path) {
    match tokio::fs::remove_file(path).await {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!(path = %path.display(), error = %e, "could not remove file"),
    }
}

/// Removes a library file's blob and thumbnail.
pub async fn remove_file_data(config: &Config, id: &str, storage_path: &str) {
    remove_quietly(&blob_path(config, storage_path)).await;
    remove_quietly(&thumb_path(config, id)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout() {
        assert_eq!(blob_rel("abcdef", "mp4"), "media/ab/abcdef.mp4");
        assert_eq!(blob_rel("a", "mp4"), "media/__/a.mp4");
    }
}
