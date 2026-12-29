//! The yt-dlp wrapper: probing, argument construction, machine-readable progress.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::exec::{self, ExecError, GroupGuard};
use crate::media::resolve::AUDIO_EXT;

pub const MISSING: &str = "yt-dlp is not installed on this server.";
/// Marker that starts every progress line we ask yt-dlp to print.
const PROGRESS_TAG: &str = "SAMEFRAME_PROGRESS";
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(24 * 3600);
const STDERR_KEEP: usize = 20;

pub const QUALITIES: &[&str] = &["best", "2160", "1440", "1080", "720", "480"];

#[derive(Debug)]
pub enum YtError {
    Missing,
    Timeout,
    Cancelled,
    /// yt-dlp failed; the message is safe to show.
    Failed(String),
}

impl YtError {
    pub fn message(&self) -> String {
        match self {
            Self::Missing => MISSING.into(),
            Self::Timeout => "The link took too long to respond.".into(),
            Self::Cancelled => "Cancelled.".into(),
            Self::Failed(m) => m.clone(),
        }
    }
}

impl From<ExecError> for YtError {
    fn from(e: ExecError) -> Self {
        match e {
            ExecError::NotFound => Self::Missing,
            ExecError::Timeout => Self::Timeout,
            ExecError::Cancelled => Self::Cancelled,
            ExecError::Io(e) => {
                tracing::warn!(error = %e, "could not run yt-dlp");
                Self::Failed("yt-dlp could not be started.".into())
            }
        }
    }
}

/// The most useful line of yt-dlp's stderr (its last `ERROR:`), trimmed for display.
pub fn error_message(stderr: &str) -> String {
    let line = stderr
        .lines()
        .rev()
        .find(|l| l.trim_start().starts_with("ERROR:"))
        .or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()))
        .unwrap_or("");
    let line = line.trim().trim_start_matches("ERROR:").trim();
    let line = match line.strip_prefix('[') {
        // "[generic] abc: Unsupported URL: …" → "abc: Unsupported URL: …"
        Some(rest) => rest.split_once("] ").map_or(line, |(_, m)| m),
        None => line,
    };
    let msg: String = line.chars().filter(|c| !c.is_control()).take(300).collect();
    if msg.is_empty() {
        "The download failed.".into()
    } else {
        msg
    }
}

// ---- probe ----------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Info {
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    pub extractor: Option<String>,
    pub is_video: bool,
    pub is_playlist: bool,
    /// The formats a download with the probe's `-f` would fetch, with their expected sizes.
    pub requested: Vec<(String, Option<f64>)>,
}

/// `Some(true)` real video codec, `Some(false)` explicitly none, `None` unknown.
fn vcodec(v: &Value) -> Option<bool> {
    match v.get("vcodec").and_then(Value::as_str) {
        Some("none") => Some(false),
        Some(c) if !c.is_empty() => Some(true),
        _ => None,
    }
}

fn size_of(v: &Value) -> Option<f64> {
    v.get("filesize")
        .and_then(Value::as_f64)
        .or_else(|| v.get("filesize_approx").and_then(Value::as_f64))
        .filter(|s| *s > 0.0)
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Reads yt-dlp's `--dump-single-json` output.
pub fn parse_info(v: &Value) -> Info {
    let is_playlist = matches!(
        v.get("_type").and_then(Value::as_str),
        Some("playlist" | "multi_video")
    );
    let formats = v
        .get("formats")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let is_video = !is_playlist
        && if formats.iter().any(|f| vcodec(f) == Some(true)) {
            true
        } else if let Some(top) = vcodec(v) {
            top
        } else if !formats.is_empty() && formats.iter().all(|f| vcodec(f) == Some(false)) {
            false
        } else {
            match v.get("video_ext").and_then(Value::as_str) {
                Some("none") => false,
                Some(_) => true,
                // Unknown: judge by extension; ffprobe has the final word after download.
                None => text(v, "ext").is_none_or(|e| !AUDIO_EXT.contains(&e.as_str())),
            }
        };
    let requested = match v.get("requested_formats").and_then(Value::as_array) {
        Some(list) => list
            .iter()
            .map(|f| (text(f, "format_id").unwrap_or_default(), size_of(f)))
            .collect(),
        None => text(v, "format_id")
            .map(|id| vec![(id, size_of(v))])
            .unwrap_or_default(),
    };
    let https = |u: String| u.starts_with("https://").then_some(u);
    Info {
        title: text(v, "title").map(|t| t.chars().take(300).collect()),
        thumbnail: text(v, "thumbnail").and_then(https),
        duration: v
            .get("duration")
            .and_then(Value::as_f64)
            .filter(|d| d.is_finite() && *d > 0.0),
        extractor: text(v, "extractor_key").or_else(|| text(v, "extractor")),
        is_video,
        is_playlist,
        requested,
    }
}

/// `--cache-dir=<dir>`: probe and download share yt-dlp's cache (player signatures etc.).
fn cache_dir_arg(cache_dir: &Path) -> OsString {
    let mut cache = OsString::from("--cache-dir=");
    cache.push(cache_dir.as_os_str());
    cache
}

/// Arguments for `yt-dlp --dump-single-json` (with `format` = the `-f` the download will use).
pub fn probe_args(url: &str, format: Option<&str>, cache_dir: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["--dump-single-json", "--no-playlist", "--no-warnings"]
        .iter()
        .map(OsString::from)
        .collect();
    if let Some(f) = format {
        args.push("-f".into());
        args.push(f.into());
    }
    args.push(cache_dir_arg(cache_dir));
    args.push("--".into());
    args.push(url.into());
    args
}

/// Runs yt-dlp with [`probe_args`] and parses its JSON.
pub async fn probe(
    bin: &str,
    args: Vec<OsString>,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<Info, YtError> {
    let mut cmd = exec::command(bin);
    cmd.args(args);
    let out = exec::run(cmd, timeout, cancel).await?;
    if !out.status.success() {
        return Err(YtError::Failed(error_message(&String::from_utf8_lossy(
            &out.stderr,
        ))));
    }
    let v: Value = serde_json::from_slice(&out.stdout)
        .map_err(|_| YtError::Failed("This link is not supported.".into()))?;
    Ok(parse_info(&v))
}

// ---- download -------------------------------------------------------------------------

/// The `-f` selector: H.264 + AAC (MP4-native, plays everywhere) at or below the cap, then
/// AV1 for caps above 1080p (H.264 rarely exists there), then anything at or below the
/// cap, then anything at all rather than failing.
pub fn format_selector(quality: &str) -> String {
    let cap = match quality.parse::<u32>() {
        Ok(h) => format!("[height<={h}]"),
        Err(_) => String::new(),
    };
    let high = quality == "best" || quality.parse::<u32>().is_ok_and(|h| h > 1080);
    let mut alts = Vec::new();
    if high {
        alts.push(format!("bv*{cap}[vcodec^=av01]+ba[acodec^=mp4a]"));
    }
    alts.push(format!("bv*{cap}[vcodec^=avc1]+ba[acodec^=mp4a]"));
    alts.push(format!("b{cap}[vcodec^=avc1][acodec^=mp4a]"));
    alts.push(format!("bv*{cap}+ba"));
    alts.push(format!("b{cap}"));
    alts.push("bv*+ba/b".into());
    alts.join("/")
}

/// Arguments for the actual download into `dir` (files named `media.<ext>`). With
/// `subs_dir`, the subtitles the site offers (not auto-generated ones, not live chat) are
/// written there as `sub.<lang>.<ext>`, converted to WebVTT where yt-dlp can. Formats
/// bigger than `max_bytes` are refused.
pub fn download_args(
    url: &str,
    quality: &str,
    max_bytes: u64,
    dir: &Path,
    cache_dir: &Path,
    subs_dir: Option<&Path>,
) -> Vec<OsString> {
    let mut out_template = dir.as_os_str().to_owned();
    out_template.push("/media.%(ext)s");
    let progress = format!(
        "download:{PROGRESS_TAG}|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|\
         %(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(info.format_id)s"
    );
    let mut args: Vec<OsString> = [
        "--no-playlist",
        "--no-warnings",
        "--newline",
        "--no-mtime",
        "--progress-template",
        &progress,
        "-f",
        &format_selector(quality),
        "--merge-output-format",
        "mp4",
        "--max-filesize",
        &max_bytes.to_string(),
        "-o",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    args.push(out_template);
    if let Some(subs) = subs_dir {
        for a in [
            "--write-subs",
            "--no-write-auto-subs",
            "--sub-langs",
            "all,-live_chat",
            "--sub-format",
            "vtt/srt/ass/best",
            "--convert-subs",
            "vtt",
            "-o",
        ] {
            args.push(a.into());
        }
        let mut template = OsString::from("subtitle:");
        template.push(subs.as_os_str());
        template.push("/sub.%(ext)s");
        args.push(template);
    }
    args.push(cache_dir_arg(cache_dir));
    args.push("--".into());
    args.push(url.into());
    args
}

/// One parsed progress line.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProgressLine {
    pub downloaded: Option<f64>,
    pub total: Option<f64>,
    pub speed: Option<f64>,
    pub eta: Option<f64>,
    pub format_id: Option<String>,
}

/// Parses a line printed by our `--progress-template` (`None` for any other output).
pub fn parse_progress(line: &str) -> Option<ProgressLine> {
    let rest = line.trim().strip_prefix(PROGRESS_TAG)?.strip_prefix('|')?;
    let mut parts = rest.split('|').map(str::trim);
    let mut num = || {
        parts
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n >= 0.0)
    };
    let downloaded = num();
    let total = num();
    let estimate = num();
    let speed = num();
    let eta = num();
    let format_id = parts
        .next()
        .filter(|s| !s.is_empty() && *s != "NA")
        .map(str::to_owned);
    Some(ProgressLine {
        downloaded,
        total: total.or(estimate),
        speed,
        eta,
        format_id,
    })
}

/// Overall progress across the formats of a merged download (video, then audio).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Progress {
    pub fraction: f64,
    pub speed: Option<f64>,
    pub eta: Option<f64>,
}

#[derive(Debug, Default)]
pub struct ProgressTracker {
    /// `(format id, expected size)` in download order, as far as known.
    parts: Vec<(String, Option<f64>)>,
    /// Bytes of the formats already finished.
    done: f64,
    current: Option<String>,
    current_bytes: f64,
    current_total: Option<f64>,
    last: f64,
}

impl ProgressTracker {
    pub fn new(expected: Vec<(String, Option<f64>)>) -> Self {
        Self {
            parts: expected,
            ..Self::default()
        }
    }

    pub fn update(&mut self, line: &ProgressLine) -> Progress {
        let fmt = line.format_id.clone().unwrap_or_default();
        if self.current.as_deref() != Some(fmt.as_str()) {
            if self.current.is_some() {
                self.done += self.current_total.unwrap_or(self.current_bytes);
            }
            self.current = Some(fmt.clone());
            self.current_bytes = 0.0;
            if !self.parts.iter().any(|(id, _)| *id == fmt) {
                self.parts.push((fmt.clone(), None));
            }
        }
        self.current_bytes = line.downloaded.unwrap_or(self.current_bytes);
        self.current_total = line.total.or_else(|| {
            self.parts
                .iter()
                .find(|(id, _)| *id == fmt)
                .and_then(|(_, s)| *s)
        });

        // Total = finished parts + this part + parts still to come.
        let idx = self
            .parts
            .iter()
            .position(|(id, _)| *id == fmt)
            .unwrap_or(0);
        let upcoming: f64 = self.parts[idx + 1..].iter().filter_map(|(_, s)| *s).sum();
        let fraction = match self.current_total {
            Some(t) if t > 0.0 => (self.done + self.current_bytes) / (self.done + t + upcoming),
            _ => self.last,
        };
        // Never go backwards, and leave the last bit for the post-processing step.
        self.last = fraction.clamp(self.last, 0.99);
        Progress {
            fraction: self.last,
            speed: line.speed,
            eta: line.eta,
        }
    }
}

/// Runs a download to completion, publishing progress into `progress`.
pub async fn download(
    bin: &str,
    args: Vec<OsString>,
    expected: Vec<(String, Option<f64>)>,
    cancel: &CancellationToken,
    progress: &watch::Sender<Progress>,
) -> Result<(), YtError> {
    let mut cmd = exec::command(bin);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(ExecError::from)?;
    let mut guard = GroupGuard::new(&child);
    let mut out = BufReader::new(child.stdout.take().expect("piped")).lines();
    let mut err = BufReader::new(child.stderr.take().expect("piped")).lines();
    let mut tracker = ProgressTracker::new(expected);
    let mut stderr_tail: Vec<String> = Vec::new();
    let (mut out_done, mut err_done) = (false, false);
    let deadline = tokio::time::sleep(DOWNLOAD_TIMEOUT);
    tokio::pin!(deadline);

    let mut handle = |line: String, from_stderr: bool| {
        if let Some(p) = parse_progress(&line) {
            progress.send_replace(tracker.update(&p));
        } else if from_stderr && !line.trim().is_empty() {
            if stderr_tail.len() == STDERR_KEEP {
                stderr_tail.remove(0);
            }
            stderr_tail.push(line);
        }
    };
    while !(out_done && err_done) {
        tokio::select! {
            l = out.next_line(), if !out_done => match l {
                Ok(Some(l)) => handle(l, false),
                _ => out_done = true,
            },
            l = err.next_line(), if !err_done => match l {
                Ok(Some(l)) => handle(l, true),
                _ => err_done = true,
            },
            () = &mut deadline => return Err(YtError::Timeout),
            () = cancel.cancelled() => return Err(YtError::Cancelled),
        }
    }
    let status = tokio::select! {
        s = child.wait() => s.map_err(ExecError::from)?,
        () = &mut deadline => return Err(YtError::Timeout),
        () = cancel.cancelled() => return Err(YtError::Cancelled),
    };
    guard.disarm();
    if status.success() {
        Ok(())
    } else {
        Err(YtError::Failed(error_message(&stderr_tail.join("\n"))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn progress_lines() {
        let p = parse_progress("SAMEFRAME_PROGRESS|1024|4096|NA|512.5|6|137").unwrap();
        assert_eq!(
            p,
            ProgressLine {
                downloaded: Some(1024.0),
                total: Some(4096.0),
                speed: Some(512.5),
                eta: Some(6.0),
                format_id: Some("137".into()),
            }
        );
        // Estimate stands in for an unknown total; NA everywhere is fine.
        let p = parse_progress("SAMEFRAME_PROGRESS|10|NA|100.0|NA|NA|NA").unwrap();
        assert_eq!((p.total, p.speed, p.format_id), (Some(100.0), None, None));
        assert!(parse_progress("[download]  10.0% of 1.00MiB").is_none());
        assert!(parse_progress("SAMEFRAME_PROGRESSX|1").is_none());
        assert_eq!(
            parse_progress("SAMEFRAME_PROGRESS|").unwrap(),
            ProgressLine::default()
        );
    }

    #[test]
    fn merged_progress() {
        let line = |d: f64, t: f64, f: &str| ProgressLine {
            downloaded: Some(d),
            total: Some(t),
            speed: Some(1.0),
            eta: Some(2.0),
            format_id: Some(f.into()),
        };
        let mut t =
            ProgressTracker::new(vec![("v".into(), Some(900.0)), ("a".into(), Some(100.0))]);
        assert!((t.update(&line(450.0, 900.0, "v")).fraction - 0.45).abs() < 1e-9);
        assert!((t.update(&line(900.0, 900.0, "v")).fraction - 0.9).abs() < 1e-9);
        assert!((t.update(&line(50.0, 100.0, "a")).fraction - 0.95).abs() < 1e-9);
        // Capped below 1 until the job is really done; never backwards.
        assert_eq!(t.update(&line(100.0, 100.0, "a")).fraction, 0.99);
        assert_eq!(t.update(&line(0.0, 100.0, "a")).fraction, 0.99);

        // Unknown plan: a single stream.
        let mut t = ProgressTracker::new(vec![]);
        assert_eq!(t.update(&line(25.0, 100.0, "x")).fraction, 0.25);
        let p = t.update(&ProgressLine::default());
        assert_eq!(p.fraction, 0.25);
    }

    #[test]
    fn info_parsing() {
        let v = json!({
            "title": "  A film ", "thumbnail": "https://i.example/t.jpg", "duration": 61.5,
            "extractor_key": "Youtube",
            "formats": [{ "format_id": "140", "vcodec": "none" }, { "format_id": "137", "vcodec": "avc1.640028" }],
            "requested_formats": [
                { "format_id": "137", "filesize": 9000 },
                { "format_id": "140", "filesize_approx": 1000 }
            ]
        });
        let i = parse_info(&v);
        assert_eq!(i.title.as_deref(), Some("A film"));
        assert_eq!(i.duration, Some(61.5));
        assert_eq!(i.extractor.as_deref(), Some("Youtube"));
        assert!(i.is_video && !i.is_playlist);
        assert_eq!(
            i.requested,
            vec![("137".into(), Some(9000.0)), ("140".into(), Some(1000.0))]
        );

        let audio = json!({ "title": "Song", "thumbnail": "http://insecure/t.jpg",
            "formats": [{ "vcodec": "none" }, { "vcodec": "none" }], "format_id": "hls" });
        let i = parse_info(&audio);
        assert!(!i.is_video);
        assert_eq!(i.thumbnail, None);
        assert_eq!(i.requested, vec![("hls".into(), None)]);

        assert!(parse_info(&json!({ "ext": "mp4" })).is_video);
        assert!(!parse_info(&json!({ "ext": "mp3" })).is_video);
        assert!(!parse_info(&json!({ "video_ext": "none", "ext": "m4a" })).is_video);
        assert!(!parse_info(&json!({ "vcodec": "none" })).is_video);
        let pl = parse_info(&json!({ "_type": "playlist", "entries": [] }));
        assert!(pl.is_playlist && !pl.is_video);
    }

    #[test]
    fn selectors_and_args() {
        assert_eq!(
            format_selector("720"),
            "bv*[height<=720][vcodec^=avc1]+ba[acodec^=mp4a]/b[height<=720][vcodec^=avc1][acodec^=mp4a]/bv*[height<=720]+ba/b[height<=720]/bv*+ba/b"
        );
        assert!(format_selector("2160").starts_with("bv*[height<=2160][vcodec^=av01]+ba"));
        assert!(format_selector("best").starts_with("bv*[vcodec^=av01]+ba[acodec^=mp4a]/"));

        let args = download_args(
            "https://x.example/v",
            "1080",
            100 * 1024 * 1024,
            Path::new("/data/tmp/dl-1"),
            Path::new("/data/cache/yt-dlp"),
            None,
        );
        let args: Vec<String> = args.into_iter().map(|a| a.into_string().unwrap()).collect();
        let pos = |a: &str| args.iter().position(|x| x == a).unwrap();
        assert_eq!(args[pos("-o") + 1], "/data/tmp/dl-1/media.%(ext)s");
        assert!(!args.iter().any(|a| a.contains("sub")));
        assert_eq!(args[pos("--max-filesize") + 1], "104857600");
        assert_eq!(args[pos("--merge-output-format") + 1], "mp4");
        assert!(args.contains(&"--no-playlist".to_owned()));
        assert!(args.contains(&"--cache-dir=/data/cache/yt-dlp".to_owned()));
        assert_eq!(&args[args.len() - 2..], ["--", "https://x.example/v"]);

        let with_subs: Vec<String> = download_args(
            "https://x.example/v",
            "1080",
            100,
            Path::new("/data/tmp/dl-1"),
            Path::new("/data/cache/yt-dlp"),
            Some(Path::new("/data/tmp/dl-1/subs")),
        )
        .into_iter()
        .map(|a| a.into_string().unwrap())
        .collect();
        let pos = |a: &str| with_subs.iter().position(|x| x == a).unwrap();
        assert!(with_subs.contains(&"--write-subs".to_owned()));
        assert!(with_subs.contains(&"--no-write-auto-subs".to_owned()));
        assert!(!with_subs.contains(&"--write-auto-subs".to_owned()));
        assert_eq!(with_subs[pos("--sub-langs") + 1], "all,-live_chat");
        assert_eq!(with_subs[pos("--convert-subs") + 1], "vtt");
        assert!(with_subs.contains(&"subtitle:/data/tmp/dl-1/subs/sub.%(ext)s".to_owned()));
        // The URL stays last, after `--`.
        assert_eq!(
            &with_subs[with_subs.len() - 2..],
            ["--", "https://x.example/v"]
        );

        let probe = probe_args(
            "https://x.example/v",
            Some("bv*+ba/b"),
            Path::new("/data/cache/yt-dlp"),
        );
        let probe: Vec<String> = probe
            .into_iter()
            .map(|a| a.into_string().unwrap())
            .collect();
        assert_eq!(
            probe,
            [
                "--dump-single-json",
                "--no-playlist",
                "--no-warnings",
                "-f",
                "bv*+ba/b",
                "--cache-dir=/data/cache/yt-dlp",
                "--",
                "https://x.example/v"
            ]
        );
    }

    #[test]
    fn error_messages() {
        assert_eq!(
            error_message("WARNING: x\nERROR: [generic] abc: Unsupported URL: https://x\n"),
            "abc: Unsupported URL: https://x"
        );
        assert_eq!(
            error_message("ERROR: Video unavailable"),
            "Video unavailable"
        );
        assert_eq!(error_message(""), "The download failed.");
        assert_eq!(error_message("plain failure"), "plain failure");
    }
}
