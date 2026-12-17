//! Subtitle tracks of library files (ARCHITECTURE §16): conversion of `.srt`/`.vtt`/
//! `.ass`/`.ssa` text to one sanitised UTF-8 WebVTT blob, extraction of text subtitle
//! streams at ingest, storage, and announcing changes to the library and to rooms.
//!
//! ffmpeg runs with the same hardening as media ingest: file protocol only, an explicit
//! input format (never sniffed), a demuxer whitelist, a time limit and an output size cap.
//! It only ever reads files the server wrote itself under server-chosen names.

pub mod lang;
pub mod text;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use encoding_rs::Encoding;
use tokio::process::Command;

use crate::db;
use crate::db::subtitles::{Insert, MAX_PER_FILE, NewSubtitle, SubtitleRow};
use crate::exec::{self, ExecError};
use crate::media::probe::{self, SubtitleStream};
use crate::media::storage;
use crate::state::AppState;
use crate::util;

pub use text::{Decoded, Vtt};

/// Largest subtitle file accepted by `POST /files/:id/subtitles`.
pub const MAX_UPLOAD_BYTES: usize = 5 * 1024 * 1024;
/// Largest WebVTT ffmpeg may write for one track.
pub const MAX_VTT_BYTES: u64 = 10 * 1024 * 1024;
/// Demuxers allowed when converting a subtitle file; the format is always forced with `-f`.
pub const SUBTITLE_INPUT_FORMATS: &str = "srt,webvtt,ass";
const CONVERT_TIMEOUT: Duration = Duration::from_secs(60);
/// Extracting streams reads the whole media file.
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(2 * 3600);

/// Text subtitle codecs browsers can be given after conversion to WebVTT.
const TEXT_CODECS: &[&str] = &["subrip", "srt", "ass", "ssa", "mov_text", "webvtt", "text"];

/// A subtitle file format, decided by the file name's extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Srt,
    WebVtt,
    /// `.ass` and `.ssa` (one demuxer reads both).
    Ass,
}

impl Format {
    pub fn from_filename(name: &str) -> Option<Self> {
        match super::names::extension(name)?.as_str() {
            "srt" => Some(Self::Srt),
            "vtt" => Some(Self::WebVtt),
            "ass" | "ssa" => Some(Self::Ass),
            _ => None,
        }
    }

    /// The ffmpeg demuxer, passed with `-f` so the content is never sniffed.
    pub fn demuxer(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::WebVtt => "webvtt",
            Self::Ass => "ass",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::WebVtt => "vtt",
            Self::Ass => "ass",
        }
    }
}

#[derive(Debug)]
pub enum SubError {
    /// Not subtitles, or no cue in them (`422`).
    NoCues,
    /// The file already has the maximum number of tracks (`409`).
    Full,
    /// The library file is gone (`404`).
    NoFile,
    /// ffmpeg is not installed.
    NoTools,
    Cancelled,
    Internal(anyhow::Error),
}

impl From<std::io::Error> for SubError {
    fn from(e: std::io::Error) -> Self {
        Self::Internal(e.into())
    }
}

impl From<sqlx::Error> for SubError {
    fn from(e: sqlx::Error) -> Self {
        Self::Internal(e.into())
    }
}

const FFMPEG_BASE: &[&str] = &["-nostdin", "-hide_banner", "-loglevel", "error", "-y"];

/// Arguments converting the subtitle file `input` (already UTF-8) to WebVTT at `output`.
pub fn convert_args(format: Format, input: &Path, output: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = FFMPEG_BASE.iter().map(OsString::from).collect();
    for a in [
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        SUBTITLE_INPUT_FORMATS,
        "-f",
        format.demuxer(),
        "-i",
    ] {
        args.push(a.into());
    }
    args.push(input.into());
    args.extend(vtt_output_args("0:s:0"));
    args.push(output.into());
    args
}

/// `-map <stream> … -f webvtt` (the output path follows).
fn vtt_output_args(stream: &str) -> Vec<OsString> {
    [
        "-map",
        stream,
        "-c:s",
        "webvtt",
        "-fs",
        &MAX_VTT_BYTES.to_string(),
        "-f",
        "webvtt",
    ]
    .iter()
    .map(OsString::from)
    .collect()
}

/// Arguments extracting the given streams of the media file `input` (one WebVTT file per
/// stream). The input goes through [`probe::add_input`] like all media.
fn append_extract_args(cmd: &mut Command, input: &Path, streams: &[(u32, PathBuf)]) {
    cmd.args(FFMPEG_BASE);
    probe::add_input(cmd, input);
    for (index, out) in streams {
        cmd.args(vtt_output_args(&format!("0:{index}"))).arg(out);
    }
}

/// Reads ffmpeg's WebVTT output (bounded) and sanitises it.
async fn read_vtt(path: &Path) -> Result<Option<Vtt>, SubError> {
    let meta = match tokio::fs::metadata(path).await {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if meta.len() > MAX_VTT_BYTES {
        return Ok(None);
    }
    let bytes = tokio::fs::read(path).await?;
    let raw = String::from_utf8_lossy(&bytes);
    Ok(text::sanitize_vtt(&raw))
}

/// Converts decoded subtitle text to sanitised WebVTT with ffmpeg.
pub async fn convert_text(state: &AppState, format: Format, text: &str) -> Result<Vtt, SubError> {
    let job = util::new_id();
    let input = storage::tmp_path(
        &state.config,
        &format!("proc-sub-{job}-in.{}", format.extension()),
    );
    let output = storage::tmp_path(&state.config, &format!("proc-sub-{job}-out.vtt"));
    storage::ensure_parent(&input).await?;
    tokio::fs::write(&input, text.as_bytes()).await?;
    let mut cmd = exec::command(&state.config.ffmpeg_bin);
    cmd.args(convert_args(format, &input, &output));
    let ran = exec::run(cmd, CONVERT_TIMEOUT, &state.shutdown).await;
    storage::remove_quietly(&input).await;
    let result = match ran {
        Ok(out) if out.status.success() => read_vtt(&output).await,
        Ok(out) => {
            tracing::debug!(stderr = %out.stderr_tail(), "ffmpeg could not read subtitles");
            Ok(None)
        }
        Err(ExecError::NotFound) => Err(SubError::NoTools),
        Err(ExecError::Cancelled) => Err(SubError::Cancelled),
        Err(e) => {
            tracing::warn!(error = %e, "subtitle conversion did not finish");
            Ok(None)
        }
    };
    storage::remove_quietly(&output).await;
    result?.ok_or(SubError::NoCues)
}

/// Content version (`?v=` and ETag) of a WebVTT text.
pub fn version_of(vtt: &str) -> String {
    util::sha256(vtt.as_bytes())[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Writes `data` to `rel` (relative to the data dir) atomically.
async fn write_blob(state: &AppState, rel: &str, data: &[u8]) -> std::io::Result<()> {
    let dst = storage::blob_path(&state.config, rel);
    let tmp = storage::tmp_path(&state.config, &format!("proc-sub-{}.part", util::new_id()));
    storage::ensure_parent(&tmp).await?;
    storage::ensure_parent(&dst).await?;
    tokio::fs::write(&tmp, data).await?;
    if let Err(e) = tokio::fs::rename(&tmp, &dst).await {
        storage::remove_quietly(&tmp).await;
        return Err(e);
    }
    Ok(())
}

/// Removes blobs (relative paths), ignoring missing ones.
pub async fn remove_blobs(state: &AppState, rels: &[String]) {
    for rel in rels {
        storage::remove_quietly(&storage::blob_path(&state.config, rel)).await;
    }
}

/// What to store with a new track.
pub struct NewTrack<'a> {
    pub file_id: &'a str,
    pub label: String,
    pub language: Option<String>,
    pub origin: &'a str,
    pub created_by: Option<&'a str>,
    /// Uploads: the original bytes, the encoding they were decoded with and their format.
    pub source: Option<(&'a [u8], &'static Encoding, Format)>,
}

/// Stores a converted track: its blobs, then the row (within the per-file limit).
pub async fn store(state: &AppState, t: NewTrack<'_>, vtt: &Vtt) -> Result<SubtitleRow, SubError> {
    let id = util::new_id();
    let vtt_rel = storage::blob_rel(&id, "vtt");
    // The kept original is named `<id>.src.<srt|vtt|ass>`: the format is needed to decode
    // it again, and the extension comes from the whitelist, never from the user.
    let src_rel = t
        .source
        .map(|(_, _, f)| storage::blob_rel(&id, &format!("src.{}", f.extension())));
    let blobs: Vec<String> = std::iter::once(vtt_rel.clone())
        .chain(src_rel.clone())
        .collect();
    let written = async {
        write_blob(state, &vtt_rel, vtt.text.as_bytes()).await?;
        if let (Some(rel), Some((bytes, _, _))) = (&src_rel, t.source) {
            write_blob(state, rel, bytes).await?;
        }
        std::io::Result::Ok(())
    };
    if let Err(e) = written.await {
        remove_blobs(state, &blobs).await;
        return Err(e.into());
    }
    let version = version_of(&vtt.text);
    let new = NewSubtitle {
        id: &id,
        file_id: t.file_id,
        label: &t.label,
        language: t.language.as_deref(),
        origin: t.origin,
        vtt_path: &vtt_rel,
        version: &version,
        source_path: src_rel.as_deref(),
        encoding: t.source.map(|(_, e, _)| e.name()),
        created_by: t.created_by,
    };
    let inserted = db::subtitles::insert(&state.db, &new, util::now_ms()).await;
    match inserted {
        Ok(Insert::Done) => {}
        other => {
            remove_blobs(state, &blobs).await;
            return Err(match other {
                Ok(Insert::Full) => SubError::Full,
                Ok(_) => SubError::NoFile,
                Err(e) => e.into(),
            });
        }
    }
    db::subtitles::get(&state.db, &id)
        .await?
        .ok_or(SubError::NoFile)
}

/// Decodes, converts and stores a subtitle file. Returns the row, the encoding used and the
/// preview.
pub async fn add_file(
    state: &AppState,
    bytes: &[u8],
    format: Format,
    forced: Option<&'static Encoding>,
    mut track: NewTrack<'_>,
    keep_source: bool,
) -> Result<(SubtitleRow, &'static Encoding, Vec<String>), SubError> {
    let decoded = text::decode(bytes, forced, track.language.as_deref());
    let vtt = convert_text(state, format, &decoded.text).await?;
    track.source = keep_source.then_some((bytes, decoded.encoding, format));
    let row = store(state, track, &vtt).await?;
    Ok((row, decoded.encoding, vtt.preview))
}

/// Re-decodes an uploaded track's kept original with `encoding` and replaces its WebVTT.
pub async fn redecode(
    state: &AppState,
    row: &SubtitleRow,
    encoding: &'static Encoding,
) -> Result<(SubtitleRow, Vec<String>), SubError> {
    let Some(src) = row.source_path.as_deref() else {
        return Err(SubError::Internal(anyhow::anyhow!("no kept original")));
    };
    let format = source_format(src);
    let bytes = tokio::fs::read(storage::blob_path(&state.config, src)).await?;
    let decoded = text::decode(&bytes, Some(encoding), None);
    let vtt = convert_text(state, format, &decoded.text).await?;
    write_blob(state, &row.vtt_path, vtt.text.as_bytes()).await?;
    let version = version_of(&vtt.text);
    if !db::subtitles::update_content(&state.db, &row.id, &version, encoding.name()).await? {
        return Err(SubError::NoFile);
    }
    let row = db::subtitles::get(&state.db, &row.id)
        .await?
        .ok_or(SubError::NoFile)?;
    Ok((row, vtt.preview))
}

/// The format of a kept original from its blob name (`….src.srt`).
fn source_format(rel: &str) -> Format {
    Format::from_filename(rel).unwrap_or(Format::Srt)
}

/// Embedded streams worth extracting (text codecs only); bitmap ones are logged and skipped.
pub fn text_streams<'a>(file_id: &str, streams: &'a [SubtitleStream]) -> Vec<&'a SubtitleStream> {
    streams
        .iter()
        .filter(|s| {
            let ok = TEXT_CODECS.contains(&s.codec.as_str());
            if !ok {
                tracing::info!(
                    file = file_id,
                    stream = s.index,
                    codec = %s.codec,
                    "skipping a subtitle stream browsers cannot show"
                );
            }
            ok
        })
        .collect()
}

/// Label of an embedded stream: its `title` tag, else the language's name, else "Track N".
fn embedded_label(s: &SubtitleStream, language: Option<&str>, n: usize) -> String {
    if let Some(t) = s
        .title
        .as_deref()
        .and_then(|t| lang::validate_label(t).ok())
    {
        return t;
    }
    lang::default_label(language, &format!("Track {n}"))
}

/// Extracts the text subtitle streams of a freshly ingested media file into tracks
/// (`origin: embedded`). Failures are logged and never fail the ingest; `Err` only on
/// shutdown. Skipped when the file already has embedded tracks (an ingest resumed after a
/// restart).
pub async fn extract_embedded(
    state: &AppState,
    file_id: &str,
    src: &Path,
    streams: &[SubtitleStream],
) -> Result<usize, SubError> {
    let wanted = text_streams(file_id, streams);
    if wanted.is_empty() {
        return Ok(0);
    }
    match db::subtitles::has_origin(&state.db, file_id, db::subtitles::EMBEDDED).await {
        Ok(false) => {}
        Ok(true) => return Ok(0),
        Err(e) => {
            tracing::warn!(file = file_id, error = %e, "subtitle lookup failed");
            return Ok(0);
        }
    }
    let room = (MAX_PER_FILE - db::subtitles::count_for_file(&state.db, file_id).await?).max(0);
    let wanted: Vec<&SubtitleStream> = wanted.into_iter().take(room as usize).collect();
    let job = util::new_id();
    let outputs: Vec<(u32, PathBuf)> = wanted
        .iter()
        .enumerate()
        .map(|(n, s)| {
            let p = storage::tmp_path(&state.config, &format!("proc-sub-{job}-{n}.vtt"));
            (s.index, p)
        })
        .collect();
    let result = extract_all(state, file_id, src, &wanted, &outputs).await;
    for (_, p) in &outputs {
        storage::remove_quietly(p).await;
    }
    result
}

async fn run_ffmpeg(state: &AppState, cmd: Command) -> Result<bool, SubError> {
    match exec::run(cmd, EXTRACT_TIMEOUT, &state.shutdown).await {
        Ok(out) if out.status.success() => Ok(true),
        Ok(out) => {
            tracing::warn!(stderr = %out.stderr_tail(), "subtitle extraction failed");
            Ok(false)
        }
        Err(ExecError::Cancelled) => Err(SubError::Cancelled),
        Err(e) => {
            tracing::warn!(error = %e, "subtitle extraction did not run");
            Ok(false)
        }
    }
}

async fn extract_all(
    state: &AppState,
    file_id: &str,
    src: &Path,
    wanted: &[&SubtitleStream],
    outputs: &[(u32, PathBuf)],
) -> Result<usize, SubError> {
    if let Some((_, first)) = outputs.first() {
        storage::ensure_parent(first).await?;
    }
    let ffmpeg = |streams: &[(u32, PathBuf)]| {
        let mut cmd = exec::command(&state.config.ffmpeg_bin);
        append_extract_args(&mut cmd, src, streams);
        cmd
    };
    // One pass over the file for all streams; if that fails, one pass per stream so a
    // single broken stream does not cost the others.
    if !run_ffmpeg(state, ffmpeg(outputs)).await? {
        for o in outputs {
            storage::remove_quietly(&o.1).await;
            run_ffmpeg(state, ffmpeg(std::slice::from_ref(o))).await?;
        }
    }
    let mut stored = 0;
    for (n, (s, (_, out))) in wanted.iter().zip(outputs).enumerate() {
        let vtt = match read_vtt(out).await {
            Ok(Some(v)) => v,
            Ok(None) => {
                tracing::info!(
                    file = file_id,
                    stream = s.index,
                    "embedded subtitle has no cues"
                );
                continue;
            }
            Err(e) => {
                tracing::warn!(file = file_id, error = ?e, "could not read extracted subtitle");
                continue;
            }
        };
        let language = s.language.as_deref().and_then(lang::from_iso639_2);
        let track = NewTrack {
            file_id,
            label: embedded_label(s, language, n + 1),
            language: language.map(str::to_owned),
            origin: db::subtitles::EMBEDDED,
            created_by: None,
            source: None,
        };
        match store(state, track, &vtt).await {
            Ok(_) => stored += 1,
            Err(SubError::Full | SubError::NoFile) => break,
            Err(e) => tracing::warn!(file = file_id, error = ?e, "could not store subtitle"),
        }
    }
    Ok(stored)
}

/// Imports the subtitle files a download fetched (`dir`, named `<anything>.<lang>.<ext>`)
/// as `origin: download` tracks. Failures are logged; returns how many were stored.
pub async fn import_dir(
    state: &AppState,
    file_id: &str,
    dir: &Path,
    created_by: Option<&str>,
) -> usize {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return 0;
    };
    let mut files = Vec::new();
    while let Ok(Some(e)) = entries.next_entry().await {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(format) = Format::from_filename(&name) else {
            continue;
        };
        if e.metadata().await.is_ok_and(|m| m.is_file()) {
            files.push((name, format, e.path()));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut stored = 0;
    for (name, format, path) in files {
        let bytes = match tokio::fs::read(&path).await {
            Ok(b) if b.len() <= MAX_UPLOAD_BYTES => b,
            Ok(_) => {
                tracing::info!(file = file_id, subtitle = %name, "downloaded subtitle too large");
                continue;
            }
            Err(e) => {
                tracing::warn!(file = file_id, error = %e, "could not read downloaded subtitle");
                continue;
            }
        };
        let language = lang::guess_from_filename(&name);
        let track = NewTrack {
            file_id,
            label: lang::default_label(language.as_deref(), super::names::stem(&name)),
            language,
            origin: db::subtitles::DOWNLOAD,
            created_by,
            source: None,
        };
        match add_file(state, &bytes, format, None, track, false).await {
            Ok(_) => stored += 1,
            Err(SubError::Full | SubError::NoFile | SubError::Cancelled) => break,
            Err(e) => {
                tracing::info!(file = file_id, subtitle = %name, error = ?e, "downloaded subtitle skipped")
            }
        }
    }
    stored
}

/// Announces a change of a file's tracks: the library `file` event and, for rooms that
/// have the file as current media or queued, a `playback`/`queue` broadcast.
pub async fn changed(state: &AppState, file_id: &str) -> sqlx::Result<()> {
    let Some(file) = db::files::get(&state.db, file_id).await? else {
        return Ok(());
    };
    let api = file.api(&state.db).await?;
    let subtitles = api.subtitles.clone();
    state.events.file(&api);
    state
        .rooms
        .file_subtitles_changed(file_id.to_owned(), subtitles)
        .await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn formats() {
        assert_eq!(Format::from_filename("Film.fa.SRT"), Some(Format::Srt));
        assert_eq!(Format::from_filename("a.vtt"), Some(Format::WebVtt));
        assert_eq!(Format::from_filename("a.ssa"), Some(Format::Ass));
        assert_eq!(Format::from_filename("a.ass"), Some(Format::Ass));
        assert_eq!(Format::from_filename("a.m3u8"), None);
        assert_eq!(Format::from_filename("a.sub"), None);
        assert_eq!(Format::from_filename("srt"), None);
        assert_eq!(source_format("media/ab/abc.src.vtt"), Format::WebVtt);
        assert_eq!(source_format("media/ab/abc.src.ass"), Format::Ass);
        assert_eq!(source_format("media/ab/abc.src.srt"), Format::Srt);
    }

    /// A hostile `.srt` (an HLS playlist, `file:`/`http:` references) is read by the
    /// forced SubRip demuxer with file IO only: ffmpeg is never allowed to pick a
    /// playlist demuxer or open another protocol.
    #[test]
    fn conversion_is_hardened() {
        let args = strings(&convert_args(
            Format::Srt,
            Path::new("/data/tmp/proc-sub-x.srt"),
            Path::new("/data/tmp/proc-sub-x.vtt"),
        ));
        let pos = |a: &str| args.iter().position(|x| x == a).unwrap();
        let input = pos("-i");
        assert_eq!(args[input + 1], "/data/tmp/proc-sub-x.srt");
        assert_eq!(args[pos("-protocol_whitelist") + 1], "file");
        assert_eq!(args[pos("-format_whitelist") + 1], "srt,webvtt,ass");
        // The demuxer is forced before the input, so the content is never probed.
        assert!(pos("-f") < input);
        assert_eq!(args[pos("-f") + 1], "srt");
        assert!(pos("-protocol_whitelist") < input && pos("-format_whitelist") < input);
        assert_eq!(args[pos("-fs") + 1], MAX_VTT_BYTES.to_string());
        assert_eq!(args.last().unwrap(), "/data/tmp/proc-sub-x.vtt");
        assert!(
            !args
                .iter()
                .any(|a| a.contains("hls") || a.contains("concat"))
        );
        for (format, demuxer) in [(Format::WebVtt, "webvtt"), (Format::Ass, "ass")] {
            let args = strings(&convert_args(format, Path::new("i"), Path::new("o")));
            assert_eq!(
                args[args.iter().position(|x| x == "-f").unwrap() + 1],
                demuxer
            );
        }
    }

    #[test]
    fn extraction_is_hardened() {
        let mut cmd = exec::command("ffmpeg");
        append_extract_args(
            &mut cmd,
            Path::new("/data/media/ab/abc.mkv"),
            &[
                (2, PathBuf::from("/t/a.vtt")),
                (3, PathBuf::from("/t/b.vtt")),
            ],
        );
        let args: Vec<String> = cmd
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let pos = |a: &str| args.iter().position(|x| x == a).unwrap();
        assert_eq!(args[pos("-protocol_whitelist") + 1], "file");
        assert_eq!(args[pos("-format_whitelist") + 1], probe::INPUT_FORMATS);
        assert!(pos("-format_whitelist") < pos("-i"));
        let maps: Vec<&String> = args
            .iter()
            .enumerate()
            .filter(|(i, _)| *i > 0 && args[i - 1] == "-map")
            .map(|(_, a)| a)
            .collect();
        assert_eq!(maps, ["0:2", "0:3"]);
        assert_eq!(args.iter().filter(|a| *a == "-fs").count(), 2);
    }

    #[test]
    fn stream_selection_and_labels() {
        let s = |index, codec: &str, language: Option<&str>, title: Option<&str>| SubtitleStream {
            index,
            codec: codec.into(),
            language: language.map(Into::into),
            title: title.map(Into::into),
        };
        let streams = [
            s(2, "subrip", Some("per"), None),
            s(3, "hdmv_pgs_subtitle", Some("eng"), None),
            s(4, "ass", Some("eng"), Some("English (SDH)")),
            s(5, "dvd_subtitle", None, None),
            s(6, "mov_text", Some("und"), Some("  ")),
        ];
        let picked: Vec<u32> = text_streams("f", &streams)
            .iter()
            .map(|s| s.index)
            .collect();
        assert_eq!(picked, [2, 4, 6]);
        assert_eq!(embedded_label(&streams[0], Some("fa"), 1), "Persian");
        assert_eq!(embedded_label(&streams[2], Some("en"), 2), "English (SDH)");
        assert_eq!(embedded_label(&streams[4], None, 3), "Track 3");
        assert_eq!(version_of("WEBVTT\n").len(), 16);
    }
}
