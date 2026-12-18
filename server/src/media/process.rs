//! The processing pipeline (ARCHITECTURE §8.2): a job queue with
//! `SAMEFRAME_PROCESS_CONCURRENCY` slots.
//!
//! Ingest: ffprobe → reject non-media → automatic stream-copy remux into MP4 for web-safe
//! codecs in other containers → `+faststart` when an MP4's `moov` sits after `mdat` →
//! thumbnail → `ready`. Convert (on demand): H.264/AAC transcode that replaces the blob on
//! success and keeps the original on failure.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::Command;

use crate::db;
use crate::db::files::{FileRow, PROCESSING, Processed};
use crate::exec::{self, ExecError};
use crate::media::names;
use crate::media::probe::{self, Analysis, Container, Plan, ProbeError};
use crate::media::storage;
use crate::media::subtitles::{self, SubError};
use crate::state::AppState;
use crate::util;

const REMUX_TIMEOUT: Duration = Duration::from_secs(2 * 3600);
const THUMB_TIMEOUT: Duration = Duration::from_secs(60);
const TRANSCODE_TIMEOUT: Duration = Duration::from_secs(24 * 3600);
const THUMB_WIDTH: u32 = 640;

pub const NOT_MEDIA: &str = "This is not a playable audio or video file.";
const NO_TOOLS: &str = "ffmpeg/ffprobe is not installed on this server.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    /// A new upload or download (status `processing`).
    Ingest,
    /// An on-demand H.264/AAC transcode (`POST /files/:id/convert`).
    Convert,
}

/// Why a job stopped without reaching a final state.
enum Stop {
    /// Server shutdown: the file stays `processing` and is picked up again on next start.
    Shutdown,
    Db(sqlx::Error),
}

impl From<sqlx::Error> for Stop {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e)
    }
}

/// Queues a job in the background.
pub fn enqueue(state: &AppState, file_id: String, job: Job) {
    let st = state.clone();
    state
        .tasks
        .spawn(async move { run(&st, &file_id, job).await });
}

/// Re-queues files left in `processing` by a previous run.
pub async fn resume_pending(state: &AppState) -> sqlx::Result<()> {
    let ids = db::files::processing_ids(&state.db).await?;
    if !ids.is_empty() {
        tracing::info!(files = ids.len(), "resuming media processing");
    }
    for id in ids {
        enqueue(state, id, Job::Ingest);
    }
    Ok(())
}

/// Waits for a processing slot, then runs the job to completion.
pub async fn run(state: &AppState, file_id: &str, job: Job) {
    let _permit = tokio::select! {
        p = state.process_slots.acquire() => match p {
            Ok(p) => p,
            Err(_) => return,
        },
        () = state.shutdown.cancelled() => return,
    };
    let row = match db::files::get(&state.db, file_id).await {
        Ok(Some(r)) if r.status == PROCESSING => r,
        Ok(_) => return,
        Err(e) => {
            tracing::error!(file = file_id, error = %e, "processing: lookup failed");
            return;
        }
    };
    let started = std::time::Instant::now();
    let res = match job {
        Job::Ingest => ingest(state, &row).await,
        Job::Convert => convert(state, &row).await,
    };
    match res {
        Ok(()) => tracing::info!(
            file = file_id,
            ?job,
            elapsed_ms = started.elapsed().as_millis() as u64,
            "processed"
        ),
        Err(Stop::Shutdown) => {
            tracing::debug!(file = file_id, "processing interrupted by shutdown")
        }
        Err(Stop::Db(e)) => tracing::error!(file = file_id, error = %e, "processing failed"),
    }
}

/// Probes and classifies `path`. The inner error is a user-facing reason.
async fn analyze(state: &AppState, path: &Path) -> Result<Result<Analysis, &'static str>, Stop> {
    match probe::probe(&state.config.ffprobe_bin, path, &state.shutdown).await {
        Ok(p) => Ok(Analysis::from_probe(&p).ok_or(NOT_MEDIA)),
        Err(ProbeError::Tool(ExecError::Cancelled)) => Err(Stop::Shutdown),
        Err(ProbeError::Tool(ExecError::NotFound)) => Ok(Err(NO_TOOLS)),
        Err(ProbeError::Tool(e)) => {
            tracing::warn!(path = %path.display(), error = %e, "ffprobe failed");
            Ok(Err("The file could not be analysed."))
        }
        Err(ProbeError::Unreadable) => Ok(Err(NOT_MEDIA)),
    }
}

/// Runs an ffmpeg command; `Ok(false)` when it failed (already logged).
async fn ffmpeg(
    state: &AppState,
    cmd: Command,
    timeout: Duration,
    what: &str,
) -> Result<bool, Stop> {
    match exec::run(cmd, timeout, &state.shutdown).await {
        Ok(out) if out.status.success() => Ok(true),
        Ok(out) => {
            tracing::warn!(step = what, stderr = %out.stderr_tail(), "ffmpeg failed");
            Ok(false)
        }
        Err(ExecError::Cancelled) => Err(Stop::Shutdown),
        Err(e) => {
            tracing::warn!(step = what, error = %e, "ffmpeg did not run");
            Ok(false)
        }
    }
}

fn ffmpeg_cmd(state: &AppState) -> Command {
    let mut cmd = exec::command(&state.config.ffmpeg_bin);
    cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"]);
    cmd
}

/// Maps the chosen video and audio streams.
fn map_main_streams(cmd: &mut Command, a: &Analysis) {
    for idx in [
        a.video.as_ref().map(|v| v.index),
        a.audio.as_ref().map(|s| s.index),
    ]
    .into_iter()
    .flatten()
    {
        cmd.arg("-map").arg(format!("0:{idx}"));
    }
}

/// Moves `from` over `to` (same filesystem), creating the directory.
async fn install(from: &Path, to: &Path) -> std::io::Result<()> {
    storage::ensure_parent(to).await?;
    tokio::fs::rename(from, to).await
}

/// Stream-copies the main streams of `src` into a fast-start MP4 at `dst`.
async fn rewrite_mp4(
    state: &AppState,
    id: &str,
    src: &Path,
    dst: &Path,
    a: &Analysis,
) -> Result<bool, Stop> {
    let tmp = storage::tmp_path(&state.config, &format!("proc-{id}.mp4"));
    let mut cmd = ffmpeg_cmd(state);
    probe::add_input(&mut cmd, src);
    map_main_streams(&mut cmd, a);
    cmd.args(["-c", "copy", "-movflags", "+faststart", "-f", "mp4"])
        .arg(&tmp);
    let ok = ffmpeg(state, cmd, REMUX_TIMEOUT, "remux").await;
    if !matches!(ok, Ok(true)) {
        storage::remove_quietly(&tmp).await;
        return ok;
    }
    if let Err(e) = install(&tmp, dst).await {
        tracing::warn!(error = %e, "could not move remuxed file into place");
        storage::remove_quietly(&tmp).await;
        return Ok(false);
    }
    Ok(true)
}

async fn needs_faststart(path: PathBuf) -> bool {
    tokio::task::spawn_blocking(move || {
        let mut f = std::fs::File::open(&path)?;
        probe::needs_faststart(&mut f)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or(false)
}

/// Renders the thumbnail; returns its version (`thumb_at`) or `None`.
async fn thumbnail(
    state: &AppState,
    id: &str,
    src: &Path,
    a: &Analysis,
) -> Result<Option<i64>, Stop> {
    let (stream, at) = match (&a.video, a.cover) {
        (Some(v), _) => (v.index, a.duration.map_or(0.0, |d| d * 0.1)),
        (None, Some(cover)) => (cover, 0.0),
        (None, None) => return Ok(None),
    };
    let tmp = storage::tmp_path(&state.config, &format!("proc-{id}.webp"));
    for seek in [at, 0.0] {
        let mut cmd = ffmpeg_cmd(state);
        if seek > 0.0 {
            cmd.arg("-ss").arg(format!("{seek:.3}"));
        }
        probe::add_input(&mut cmd, src);
        cmd.arg("-map")
            .arg(format!("0:{stream}"))
            .args(["-frames:v", "1", "-vf"])
            .arg(format!("scale='min({THUMB_WIDTH},iw)':-2"))
            .args(["-c:v", "libwebp", "-quality", "75", "-f", "webp"])
            .arg(&tmp);
        let ok = ffmpeg(state, cmd, THUMB_TIMEOUT, "thumbnail").await?;
        let written = tokio::fs::metadata(&tmp).await.is_ok_and(|m| m.len() > 0);
        if ok && written {
            let dst = storage::thumb_path(&state.config, id);
            return Ok(match install(&tmp, &dst).await {
                Ok(()) => Some(util::now_ms()),
                Err(e) => {
                    tracing::warn!(error = %e, "could not store thumbnail");
                    None
                }
            });
        }
        storage::remove_quietly(&tmp).await;
        if seek == 0.0 {
            break;
        }
    }
    Ok(None)
}

/// Writes the final state and announces it. Cleans up if the file vanished meanwhile.
async fn finish(state: &AppState, row: &FileRow, p: Processed) -> Result<(), Stop> {
    if !db::files::set_ready(&state.db, &row.id, &p).await? {
        // Deleted (or otherwise changed) while we were working: drop what we produced.
        if db::files::get(&state.db, &row.id).await?.is_none() {
            storage::remove_file_data(&state.config, &row.id, &p.storage_path).await;
        }
        return Ok(());
    }
    publish(state, &row.id).await
}

async fn publish(state: &AppState, id: &str) -> Result<(), Stop> {
    if let Some(f) = db::files::get(&state.db, id).await? {
        state.events.file(&f.api(&state.db).await?);
    }
    Ok(())
}

/// Marks the file `failed`. Non-media blobs are removed; on tool errors the blob is kept.
async fn fail(state: &AppState, row: &FileRow, reason: &str) -> Result<(), Stop> {
    db::files::set_failed(&state.db, &row.id, reason).await?;
    if reason == NOT_MEDIA {
        storage::remove_file_data(&state.config, &row.id, &row.storage_path).await;
    }
    publish(state, &row.id).await
}

async fn file_size(path: &Path, fallback: i64) -> i64 {
    tokio::fs::metadata(path)
        .await
        .map_or(fallback, |m| m.len() as i64)
}

fn processed(
    row: &FileRow,
    a: &Analysis,
    storage_path: String,
    name: String,
    size: i64,
) -> Processed {
    let v = a.video.as_ref();
    Processed {
        name,
        storage_path,
        size,
        mime: a.mime().to_owned(),
        kind: a.kind().to_owned(),
        duration: a.duration,
        width: v.and_then(|v| v.width),
        height: v.and_then(|v| v.height),
        video_codec: v.map(|v| v.codec.clone()),
        audio_codec: a.audio.as_ref().map(|s| s.codec.clone()),
        container: Some(a.container_label().to_owned()),
        compat: a.compat().to_owned(),
        thumb_at: row.thumb_at,
        error: None,
    }
}

async fn ingest(state: &AppState, row: &FileRow) -> Result<(), Stop> {
    let cfg = &state.config;
    let mut src = storage::blob_path(cfg, &row.storage_path);
    let mut a = match analyze(state, &src).await? {
        Ok(a) => a,
        Err(reason) => return fail(state, row, reason).await,
    };
    let mut rel = row.storage_path.clone();
    let mut name = row.name.clone();

    // Uploads arrive under a neutral `.bin` name; the blob's extension is chosen from what
    // ffprobe found, never from the user's file name.
    let named = storage::blob_rel(&row.id, a.extension());
    if named != rel {
        let dst = storage::blob_path(cfg, &named);
        match tokio::fs::rename(&src, &dst).await {
            Ok(()) => {
                rel = named;
                src = dst;
            }
            Err(e) => tracing::warn!(file = %row.id, error = %e, "could not rename blob"),
        }
    }

    // Text subtitle streams become tracks now, from the original: the remux and any later
    // conversion keep only the audio and video streams.
    match subtitles::extract_embedded(state, &row.id, &src, &a.subtitles).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(file = %row.id, tracks = n, "extracted embedded subtitles"),
        Err(SubError::Cancelled) => return Err(Stop::Shutdown),
        Err(e) => tracing::warn!(file = %row.id, error = ?e, "subtitle extraction failed"),
    }

    if a.plan == Plan::Remux {
        let ext = if a.video.is_some() { "mp4" } else { "m4a" };
        let new_rel = storage::blob_rel(&row.id, ext);
        let dst = storage::blob_path(cfg, &new_rel);
        if rewrite_mp4(state, &row.id, &src, &dst, &a).await? {
            if new_rel != rel {
                storage::remove_quietly(&src).await;
            }
            rel = new_rel;
            name = names::with_extension(&name, ext);
            a.container = Container::Mp4;
            a.plan = Plan::Ok;
        }
    } else if a.container.is_iso() && needs_faststart(src.clone()).await {
        // Same path: the rewrite goes through a temp file and replaces the blob atomically.
        if !rewrite_mp4(state, &row.id, &src, &src, &a).await? {
            tracing::warn!(file = %row.id, "faststart rewrite failed; keeping the original");
        }
    }

    let path = storage::blob_path(cfg, &rel);
    let thumb_at = thumbnail(state, &row.id, &path, &a).await?;
    let size = file_size(&path, row.size).await;
    let mut p = processed(row, &a, rel, name, size);
    p.thumb_at = thumb_at;
    finish(state, row, p).await
}

async fn convert(state: &AppState, row: &FileRow) -> Result<(), Stop> {
    let cfg = &state.config;
    let src = storage::blob_path(cfg, &row.storage_path);
    // On failure the file goes back to `ready` exactly as it was, with an explanation.
    let restore = |reason: &str| Processed {
        name: row.name.clone(),
        storage_path: row.storage_path.clone(),
        size: row.size,
        mime: row.mime.clone(),
        kind: row.kind.clone(),
        duration: row.duration,
        width: row.width,
        height: row.height,
        video_codec: row.video_codec.clone(),
        audio_codec: row.audio_codec.clone(),
        container: row.container.clone(),
        compat: row.compat.clone(),
        thumb_at: row.thumb_at,
        error: Some(format!("Conversion failed: {reason}")),
    };
    let a = match analyze(state, &src).await? {
        Ok(a) => a,
        Err(reason) => return finish(state, row, restore(reason)).await,
    };

    let video = a.video.is_some();
    let ext = if video { "mp4" } else { "m4a" };
    let tmp = storage::tmp_path(cfg, &format!("proc-{}.{ext}", row.id));
    let mut cmd = ffmpeg_cmd(state);
    probe::add_input(&mut cmd, &src);
    map_main_streams(&mut cmd, &a);
    if video {
        cmd.args([
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "21",
            "-pix_fmt",
            "yuv420p",
            // yuv420p needs even dimensions.
            "-vf",
            "scale=trunc(iw/2)*2:trunc(ih/2)*2",
        ]);
    }
    if a.audio.is_some() {
        let bitrate = if video { "160k" } else { "192k" };
        cmd.args(["-c:a", "aac", "-b:a", bitrate, "-ac", "2"]);
    }
    cmd.args(["-movflags", "+faststart", "-f", "mp4"]).arg(&tmp);

    let ok = match ffmpeg(state, cmd, TRANSCODE_TIMEOUT, "transcode").await {
        Ok(ok) => ok,
        Err(stop) => {
            storage::remove_quietly(&tmp).await;
            return Err(stop);
        }
    };
    let new_rel = storage::blob_rel(&row.id, ext);
    let dst = storage::blob_path(cfg, &new_rel);
    if !ok {
        storage::remove_quietly(&tmp).await;
        return finish(state, row, restore("ffmpeg could not transcode this file.")).await;
    }
    if let Err(e) = install(&tmp, &dst).await {
        tracing::warn!(error = %e, "could not move converted file into place");
        storage::remove_quietly(&tmp).await;
        return finish(state, row, restore("the result could not be stored.")).await;
    }
    if new_rel != row.storage_path {
        storage::remove_quietly(&src).await;
    }

    let mut converted = match analyze(state, &dst).await? {
        Ok(a) => a,
        Err(reason) => {
            // Should not happen; the original is gone, so report the file as broken.
            storage::remove_quietly(&dst).await;
            return fail(state, row, reason).await;
        }
    };
    converted.plan = Plan::Ok;
    let thumb_at = match row.thumb_at {
        Some(t) => Some(t),
        None => thumbnail(state, &row.id, &dst, &converted).await?,
    };
    let size = file_size(&dst, row.size).await;
    let name = names::with_extension(&row.name, ext);
    let mut p = processed(row, &converted, new_rel, name, size);
    p.thumb_at = thumb_at;
    finish(state, row, p).await
}

/// Removes leftovers of interrupted processing (`tmp/proc-*`). Call before workers start.
pub async fn clean_tmp(tmp_dir: &Path) {
    let Ok(mut dir) = tokio::fs::read_dir(tmp_dir).await else {
        return;
    };
    while let Ok(Some(entry)) = dir.next_entry().await {
        if entry.file_name().to_string_lossy().starts_with("proc-") {
            storage::remove_quietly(&entry.path()).await;
        }
    }
}
