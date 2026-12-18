//! The download scheduler: promotes `scheduled` jobs when their time comes and runs up to
//! `SAMEFRAME_DOWNLOAD_CONCURRENCY` `queued` jobs (oldest first). Jobs live in SQLite and
//! survive restarts.
//!
//! A job: probing (yt-dlp `--dump-single-json`, video-only rule) → downloading (progress
//! pushed at most twice a second) → ffprobe must confirm a video stream → the file joins
//! the library and the processing pipeline (`processing`) → `completed` with `fileId`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

use super::ytdlp::{self, Progress, YtError};
use crate::db;
use crate::db::files::READY;
use crate::exec;
use crate::media::probe::{self, Analysis};
use crate::media::process::{self, Job};
use crate::media::{names, storage, subtitles};
use crate::state::AppState;
use crate::util;

const PROBE_TIMEOUT: Duration = Duration::from_secs(60);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(500);
const IDLE_RECHECK: Duration = Duration::from_secs(60);
/// How often a running download checks that the disk keeps its free-space floor.
const DISK_CHECK_INTERVAL: Duration = Duration::from_secs(5);

/// Whether the data disk is down to its free-space floor.
fn disk_full(state: &AppState) -> bool {
    storage::headroom(&state.config, &state.config.data_dir) == Some(0)
}

/// Runtime bookkeeping shared by the API and the scheduler.
#[derive(Default)]
pub struct Downloads {
    wake: Notify,
    /// Jobs with a live worker, and how to stop them.
    running: Mutex<HashMap<String, CancellationToken>>,
}

impl Downloads {
    /// Asks the scheduler to look at the queue now.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Stops a running job's worker (the API has already marked it `cancelled`).
    pub fn cancel(&self, id: &str) {
        if let Some(token) = self.running.lock().expect("poisoned").remove(id) {
            token.cancel();
        }
        self.wake();
    }

    fn running(&self) -> usize {
        self.running.lock().expect("poisoned").len()
    }

    fn finish(&self, id: &str) {
        self.running.lock().expect("poisoned").remove(id);
        self.wake();
    }
}

/// Whether yt-dlp can be run at all.
pub fn ytdlp_available(state: &AppState) -> bool {
    exec::find_executable(&state.config.ytdlp_bin).is_some()
}

fn job_dir(state: &AppState, id: &str) -> PathBuf {
    storage::tmp_path(&state.config, &format!("dl-{id}"))
}

/// yt-dlp's cache directory, shared by every probe and download.
pub fn cache_dir(state: &AppState) -> PathBuf {
    state.config.data_dir.join("cache").join("yt-dlp")
}

/// Announces a job's current state to its creator and the admins.
pub async fn publish(state: &AppState, id: &str) {
    match db::downloads::get(&state.db, id).await {
        Ok(Some(row)) => state.events.download(&row.to_api(), row.created_by.clone()),
        Ok(None) => {}
        Err(e) => tracing::warn!(download = id, error = %e, "could not load download"),
    }
}

/// Prepares the table after a restart and starts the scheduler.
pub async fn start(state: &AppState) -> sqlx::Result<()> {
    db::downloads::reset_interrupted(&state.db, util::now_ms()).await?;
    // Partial downloads of a previous run start over.
    if let Ok(mut dir) = tokio::fs::read_dir(state.config.tmp_dir()).await {
        while let Ok(Some(entry)) = dir.next_entry().await {
            if entry.file_name().to_string_lossy().starts_with("dl-") {
                let _ = tokio::fs::remove_dir_all(entry.path()).await;
            }
        }
    }
    let st = state.clone();
    state.tasks.spawn(async move { scheduler(st).await });
    Ok(())
}

async fn scheduler(state: AppState) {
    loop {
        if let Err(e) = tick(&state).await {
            tracing::error!(error = %e, "download scheduler");
        }
        let wait = match db::downloads::next_start_at(&state.db).await {
            Ok(Some(at)) => Duration::from_millis((at - util::now_ms()).clamp(0, 60_000) as u64),
            _ => IDLE_RECHECK,
        };
        tokio::select! {
            () = state.downloads.wake.notified() => {}
            () = tokio::time::sleep(wait) => {}
            () = state.shutdown.cancelled() => break,
        }
    }
}

async fn tick(state: &AppState) -> sqlx::Result<()> {
    let now = util::now_ms();
    for id in db::downloads::promote_scheduled(&state.db, now).await? {
        publish(state, &id).await;
    }
    while state.downloads.running() < state.config.download_concurrency {
        let Some(id) = db::downloads::claim_next(&state.db, util::now_ms()).await? else {
            break;
        };
        let token = state.shutdown.child_token();
        state
            .downloads
            .running
            .lock()
            .expect("poisoned")
            .insert(id.clone(), token.clone());
        publish(state, &id).await;
        let st = state.clone();
        state.tasks.spawn(async move {
            run_job(&st, &id, &token).await;
            st.downloads.finish(&id);
        });
    }
    Ok(())
}

/// Why a job ended early.
enum Outcome {
    /// Cancelled by the user or the server is stopping: the status is already right.
    Stopped,
    /// Fails the job with a message for the user.
    Failed(String),
}

impl From<YtError> for Outcome {
    fn from(e: YtError) -> Self {
        match e {
            YtError::Cancelled => Self::Stopped,
            other => Self::Failed(other.message()),
        }
    }
}

impl From<sqlx::Error> for Outcome {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!(error = %e, "download job database error");
        Self::Failed("Internal error.".into())
    }
}

async fn run_job(state: &AppState, id: &str, token: &CancellationToken) {
    let dir = job_dir(state, id);
    let result = job(state, id, token, &dir).await;
    let _ = tokio::fs::remove_dir_all(&dir).await;
    match result {
        Ok(()) | Err(Outcome::Stopped) => {}
        Err(Outcome::Failed(msg)) => {
            tracing::info!(download = id, reason = %msg, "download failed");
            match db::downloads::fail(&state.db, id, &msg, util::now_ms()).await {
                Ok(true) => publish(state, id).await,
                Ok(false) => {}
                Err(e) => tracing::error!(download = id, error = %e, "could not record failure"),
            }
        }
    }
}

async fn job(
    state: &AppState,
    id: &str,
    token: &CancellationToken,
    dir: &Path,
) -> Result<(), Outcome> {
    let cfg = &state.config;
    let Some(row) = db::downloads::get(&state.db, id).await? else {
        return Err(Outcome::Stopped);
    };
    if !ytdlp_available(state) {
        return Err(Outcome::Failed(ytdlp::MISSING.into()));
    }
    if disk_full(state) {
        return Err(Outcome::Failed(storage::DISK_FULL.into()));
    }
    // Checked again here: DNS may have changed since the job was created.
    super::check_url(&row.url, cfg.allow_private_downloads)
        .await
        .map_err(|m| Outcome::Failed(m.into()))?;

    // 1. Probe with the same format selector the download will use.
    let selector = ytdlp::format_selector(&row.quality);
    let _ = tokio::fs::create_dir_all(cache_dir(state)).await;
    let info = ytdlp::probe(
        &cfg.ytdlp_bin,
        ytdlp::probe_args(&row.url, Some(&selector), &cache_dir(state)),
        PROBE_TIMEOUT,
        token,
    )
    .await?;
    if info.is_playlist {
        return Err(Outcome::Failed(
            "Playlists are not supported; use a link to a single video.".into(),
        ));
    }
    if !info.is_video {
        return Err(Outcome::Failed("This link is not a video.".into()));
    }
    if db::downloads::set_meta(
        &state.db,
        id,
        info.title.as_deref(),
        info.thumbnail.as_deref(),
    )
    .await?
    {
        publish(state, id).await;
    }

    // 2. Download. Subtitles are best effort: if the run that fetches them fails, the
    //    video is fetched again without them (yt-dlp writes subtitles before the video, so
    //    little is lost).
    let subs_dir = dir.join("subs");
    let subs = row.subtitles.then_some(subs_dir.as_path());
    let mut result = transfer(state, id, token, &row, &info.requested, dir, subs).await?;
    if subs.is_some() && matches!(result, Err(YtError::Failed(_))) {
        tracing::info!(
            download = id,
            "download with subtitles failed; retrying without them"
        );
        result = transfer(state, id, token, &row, &info.requested, dir, None).await?;
    }
    result?;

    // 3. ffprobe has the final word: it must be a video.
    let output = find_output(dir)
        .await
        .ok_or_else(|| Outcome::Failed("The download produced no file.".into()))?;
    let analysis = match probe::probe(&cfg.ffprobe_bin, &output, token).await {
        Ok(p) => Analysis::from_probe(&p),
        Err(probe::ProbeError::Tool(exec::ExecError::Cancelled)) => return Err(Outcome::Stopped),
        Err(_) => None,
    };
    let Some(analysis) = analysis.filter(Analysis::has_real_video) else {
        return Err(Outcome::Failed(
            "The downloaded file is not a video.".into(),
        ));
    };

    // 4. Into the library and the processing pipeline.
    let file_id = util::new_id();
    let ext = analysis.extension();
    let rel = storage::blob_rel(&file_id, ext);
    let dst = storage::blob_path(cfg, &rel);
    let moved = async {
        storage::ensure_parent(&dst).await?;
        tokio::fs::rename(&output, &dst).await
    };
    moved
        .await
        .map_err(|e| Outcome::Failed(format!("Could not store the file: {e}")))?;
    let size = tokio::fs::metadata(&dst)
        .await
        .map_or(0, |m| m.len() as i64);
    let base = names::sanitize_name(
        info.title.as_deref().unwrap_or("Download"),
        names::MAX_NAME_CHARS - ext.len() - 1,
        "Download",
    );
    let name = format!("{base}.{ext}");
    let folder = match row.folder_id.as_deref() {
        Some(f) if db::folders::exists(&state.db, f).await? => Some(f),
        _ => None,
    };
    let new = db::files::NewFile {
        id: &file_id,
        folder_id: folder,
        name: &name,
        storage_path: &rel,
        size,
        mime: analysis.mime(),
        kind: analysis.kind(),
        owner_id: row.created_by.as_deref(),
        source: "download",
        source_url: Some(&row.url),
    };
    if let Err(e) = db::files::insert(&state.db, &new, util::now_ms()).await {
        storage::remove_quietly(&dst).await;
        return Err(e.into());
    }
    if !db::downloads::set_processing(&state.db, id, &file_id).await? {
        // Cancelled at the last moment: undo.
        db::files::delete(&state.db, &file_id).await?;
        storage::remove_quietly(&dst).await;
        return Err(Outcome::Stopped);
    }
    publish(state, id).await;
    if let Some(f) = db::files::get(&state.db, &file_id).await? {
        state.events.file(&f.api(&state.db).await?);
    }
    // The transfer slot is free; processing has its own concurrency limit.
    state.downloads.finish(id);
    process::run(state, &file_id, Job::Ingest).await;

    let file = db::files::get(&state.db, &file_id).await?;
    match file {
        Some(f) if f.status == READY => {
            // The fetched subtitles become tracks; a failure here never fails the job.
            if subs.is_some() {
                let added =
                    subtitles::import_dir(state, &file_id, &subs_dir, row.created_by.as_deref())
                        .await;
                if added > 0
                    && let Err(e) = subtitles::changed(state, &file_id).await
                {
                    tracing::warn!(download = id, error = %e, "could not announce subtitles");
                }
            }
            if db::downloads::complete(&state.db, id, util::now_ms()).await? {
                publish(state, id).await;
            }
            Ok(())
        }
        // Still processing: interrupted by shutdown; the restart completes it.
        Some(f) if f.status == db::files::PROCESSING => Err(Outcome::Stopped),
        Some(f) => Err(Outcome::Failed(
            f.error.unwrap_or_else(|| "Processing failed.".into()),
        )),
        None => Err(Outcome::Failed("The file was deleted.".into())),
    }
}

/// One yt-dlp run into a fresh `dir`, pushing progress at most every PROGRESS_INTERVAL.
/// The outer error ends the job; the inner one is yt-dlp's own.
async fn transfer(
    state: &AppState,
    id: &str,
    token: &CancellationToken,
    row: &db::downloads::DownloadRow,
    requested: &[(String, Option<f64>)],
    dir: &Path,
    subs: Option<&Path>,
) -> Result<Result<(), YtError>, Outcome> {
    let cfg = &state.config;
    let _ = tokio::fs::remove_dir_all(dir).await;
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| Outcome::Failed(format!("Could not create a work directory: {e}")))?;
    let args = ytdlp::download_args(
        &row.url,
        &row.quality,
        cfg.max_download_mb,
        dir,
        &cache_dir(state),
        subs,
    );
    let (tx, mut rx) = watch::channel(Progress::default());
    let download = ytdlp::download(&cfg.ytdlp_bin, args, requested.to_vec(), token, &tx);
    tokio::pin!(download);
    let mut tick = tokio::time::interval(PROGRESS_INTERVAL);
    let mut disk_check = tokio::time::interval(DISK_CHECK_INTERVAL);
    loop {
        tokio::select! {
            r = &mut download => return Ok(r),
            _ = disk_check.tick() => {
                // Dropping `download` kills yt-dlp; the work directory is removed after.
                if disk_full(state) {
                    return Err(Outcome::Failed(format!(
                        "{} The download was stopped.",
                        storage::DISK_FULL
                    )));
                }
            }
            _ = tick.tick() => {
                if rx.has_changed().unwrap_or(false) {
                    let p = *rx.borrow_and_update();
                    if db::downloads::set_progress(&state.db, id, p.fraction, p.speed, p.eta).await? {
                        publish(state, id).await;
                    }
                }
            }
        }
    }
}

/// The finished download: the largest regular file that is not a leftover fragment.
async fn find_output(dir: &Path) -> Option<PathBuf> {
    let mut entries = tokio::fs::read_dir(dir).await.ok()?;
    let mut best: Option<(u64, PathBuf)> = None;
    while let Ok(Some(e)) = entries.next_entry().await {
        let name = e.file_name().to_string_lossy().into_owned();
        if [".part", ".ytdl", ".temp", ".tmp"]
            .iter()
            .any(|s| name.ends_with(s))
            || name.contains(".part-Frag")
        {
            continue;
        }
        let Ok(meta) = e.metadata().await else {
            continue;
        };
        if meta.is_file() && best.as_ref().is_none_or(|(s, _)| meta.len() > *s) {
            best = Some((meta.len(), e.path()));
        }
    }
    best.map(|(_, p)| p)
}
