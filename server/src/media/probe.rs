//! `ffprobe` and browser-compatibility classification (ARCHITECTURE §8.2), plus the MP4
//! top-level atom scan that decides whether a `+faststart` rewrite is needed.

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::exec::{self, ExecError};

const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

/// Demuxers ffmpeg/ffprobe may use on library media: the containers the pipeline plays or
/// remuxes (ARCHITECTURE §8.2) plus the legacy ones kept for "Convert" (AVI, MPEG-TS, FLV,
/// ASF/WMV). Playlist, network and multi-file demuxers (hls, dash, concat, sdp, rtsp,
/// image2, …) are deliberately absent: a crafted upload must not make ffmpeg fetch URLs or
/// read other local files.
pub const INPUT_FORMATS: &str =
    "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,ogg,mp3,flac,wav,aac,avi,mpegts,flv,asf";

/// Adds `path` as the input of an ffmpeg/ffprobe command, restricted to local file IO and
/// [`INPUT_FORMATS`]. Every invocation that reads user-provided media goes through this.
pub fn add_input(cmd: &mut Command, path: &Path) {
    cmd.args([
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        INPUT_FORMATS,
        "-i",
    ])
    .arg(path);
}

// ---- ffprobe JSON ---------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
pub struct ProbeJson {
    #[serde(default)]
    pub streams: Vec<RawStream>,
    pub format: Option<RawFormat>,
}

#[derive(Debug, Default, Deserialize)]
pub struct RawStream {
    pub index: u32,
    pub codec_name: Option<String>,
    pub codec_type: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub pix_fmt: Option<String>,
    pub duration: Option<String>,
    #[serde(default)]
    pub disposition: HashMap<String, i64>,
    #[serde(default)]
    pub tags: HashMap<String, String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct RawFormat {
    pub format_name: Option<String>,
    pub duration: Option<String>,
    #[serde(default)]
    pub tags: HashMap<String, String>,
}

#[derive(Debug)]
pub enum ProbeError {
    /// ffprobe could not run (missing, timed out…).
    Tool(ExecError),
    /// ffprobe ran but the file is not readable media.
    Unreadable,
}

/// Runs `ffprobe` on `path`.
pub async fn probe(
    ffprobe: &str,
    path: &Path,
    cancel: &CancellationToken,
) -> Result<ProbeJson, ProbeError> {
    let mut cmd = exec::command(ffprobe);
    cmd.args([
        "-v",
        "error",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
    ]);
    add_input(&mut cmd, path);
    let out = exec::run(cmd, PROBE_TIMEOUT, cancel)
        .await
        .map_err(ProbeError::Tool)?;
    if !out.status.success() {
        tracing::debug!(path = %path.display(), stderr = %out.stderr_tail(), "ffprobe rejected file");
        return Err(ProbeError::Unreadable);
    }
    serde_json::from_slice(&out.stdout).map_err(|_| ProbeError::Unreadable)
}

// ---- classification -------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    /// ISO base media (MP4, M4A, MOV).
    Mp4,
    Mov,
    WebM,
    Matroska,
    Ogg,
    Mp3,
    Flac,
    Wav,
    Aac,
    Other,
}

impl Container {
    pub fn is_iso(self) -> bool {
        matches!(self, Self::Mp4 | Self::Mov)
    }
}

/// What has to happen before browsers can play the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    Ok,
    /// Web-safe codecs in a non-web container: stream-copy into MP4.
    Remux,
    Transcode,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VideoStream {
    pub index: u32,
    pub codec: String,
    pub pix_fmt: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioStream {
    pub index: u32,
    pub codec: String,
}

/// A subtitle stream (any codec; only text ones are extracted).
#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleStream {
    pub index: u32,
    pub codec: String,
    /// The `language` tag (ISO 639-2, e.g. `per`, `eng`), if any.
    pub language: Option<String>,
    /// The `title` tag, if any.
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    pub container: Container,
    /// A real video stream (attached cover art does not count).
    pub video: Option<VideoStream>,
    pub audio: Option<AudioStream>,
    /// Embedded cover art (attached picture) stream index.
    pub cover: Option<u32>,
    pub duration: Option<f64>,
    pub plan: Plan,
    pub subtitles: Vec<SubtitleStream>,
}

const IMAGE_CODECS: &[&str] = &["png", "mjpeg", "bmp", "gif", "webp", "tiff"];
const MP4_AUDIO: &[&str] = &["aac", "mp3", "opus"];
const WEBM_VIDEO: &[&str] = &["vp8", "vp9", "av1"];
const WEBM_AUDIO: &[&str] = &["opus", "vorbis"];

fn mp4_video_ok(v: &VideoStream) -> bool {
    match v.codec.as_str() {
        // Browsers decode 8-bit 4:2:0 H.264 only.
        "h264" => v
            .pix_fmt
            .as_deref()
            .is_none_or(|p| matches!(p, "yuv420p" | "yuvj420p")),
        "av1" => true,
        _ => false,
    }
}

fn parse_secs(s: &Option<String>) -> Option<f64> {
    s.as_deref()
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0)
}

impl Analysis {
    /// Classifies probe output. `None` when there is no audio or video stream at all.
    pub fn from_probe(p: &ProbeJson) -> Option<Self> {
        let codec = |s: &RawStream| s.codec_name.clone().unwrap_or_default();
        let is_type = |s: &RawStream, t: &str| s.codec_type.as_deref() == Some(t);
        let attached = |s: &RawStream| s.disposition.get("attached_pic").copied() == Some(1);

        let has_audio = p.streams.iter().any(|s| is_type(s, "audio"));
        let is_cover =
            |s: &RawStream| attached(s) || (has_audio && IMAGE_CODECS.contains(&codec(s).as_str()));
        let pick = |want: &dyn Fn(&RawStream) -> bool| {
            let all: Vec<&RawStream> = p.streams.iter().filter(|s| want(s)).collect();
            all.iter()
                .find(|s| s.disposition.get("default").copied() == Some(1))
                .or(all.first())
                .copied()
        };
        let video = pick(&|s| is_type(s, "video") && !is_cover(s)).map(|s| VideoStream {
            index: s.index,
            codec: codec(s),
            pix_fmt: s.pix_fmt.clone(),
            width: s.width,
            height: s.height,
        });
        let audio = pick(&|s| is_type(s, "audio")).map(|s| AudioStream {
            index: s.index,
            codec: codec(s),
        });
        if video.is_none() && audio.is_none() {
            return None;
        }
        let cover = p
            .streams
            .iter()
            .find(|s| is_type(s, "video") && is_cover(s))
            .map(|s| s.index);

        let format = p.format.as_ref();
        let format_name = format.and_then(|f| f.format_name.as_deref()).unwrap_or("");
        let duration = format.and_then(|f| parse_secs(&f.duration)).or_else(|| {
            p.streams
                .iter()
                .filter_map(|s| parse_secs(&s.duration))
                .reduce(f64::max)
        });

        let vcodec = video.as_ref().map(|v| v.codec.as_str());
        let acodec = audio.as_ref().map(|a| a.codec.as_str());
        let webm_codecs = vcodec.is_none_or(|c| WEBM_VIDEO.contains(&c))
            && acodec.is_none_or(|c| WEBM_AUDIO.contains(&c));
        let mp4_codecs = video.as_ref().is_none_or(mp4_video_ok)
            && acodec.is_none_or(|c| MP4_AUDIO.contains(&c));
        let audio_only = video.is_none();

        let first = format_name.split(',').next().unwrap_or("");
        let container = if format_name.contains("mp4") || first == "mov" {
            let brand = format.and_then(|f| f.tags.get("major_brand"));
            if brand.is_some_and(|b| b.trim() == "qt") {
                Container::Mov
            } else {
                Container::Mp4
            }
        } else if first == "matroska" || first == "webm" {
            if webm_codecs {
                Container::WebM
            } else {
                Container::Matroska
            }
        } else {
            match first {
                "ogg" => Container::Ogg,
                "mp3" => Container::Mp3,
                "flac" => Container::Flac,
                "wav" => Container::Wav,
                "aac" => Container::Aac,
                _ => Container::Other,
            }
        };

        let native_audio = audio_only
            && match container {
                Container::Ogg => acodec.is_some_and(|c| matches!(c, "vorbis" | "opus" | "flac")),
                Container::Mp3 => acodec == Some("mp3"),
                Container::Flac => acodec == Some("flac"),
                Container::Wav => acodec.is_some_and(|c| {
                    matches!(c, "pcm_s16le" | "pcm_s24le" | "pcm_u8" | "pcm_f32le")
                }),
                Container::Aac => acodec == Some("aac"),
                _ => false,
            };

        let plan = match container {
            Container::Mp4 | Container::Mov if mp4_codecs => Plan::Ok,
            Container::WebM => Plan::Ok,
            _ if native_audio => Plan::Ok,
            Container::Mp4 | Container::Mov => Plan::Transcode,
            _ if mp4_codecs => Plan::Remux,
            _ => Plan::Transcode,
        };

        let tag = |s: &RawStream, key: &str| {
            s.tags
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let subtitles = p
            .streams
            .iter()
            .filter(|s| is_type(s, "subtitle"))
            .map(|s| SubtitleStream {
                index: s.index,
                codec: codec(s),
                language: tag(s, "language"),
                title: tag(s, "title"),
            })
            .collect();

        Some(Self {
            container,
            video,
            audio,
            cover,
            duration,
            plan,
            subtitles,
        })
    }

    pub fn kind(&self) -> &'static str {
        if self.video.is_some() {
            "video"
        } else {
            "audio"
        }
    }

    /// Short container label for the API.
    pub fn container_label(&self) -> &'static str {
        match self.container {
            Container::Mp4 if self.video.is_none() => "m4a",
            Container::Mp4 => "mp4",
            Container::Mov => "mov",
            Container::WebM => "webm",
            Container::Matroska => "mkv",
            Container::Ogg => "ogg",
            Container::Mp3 => "mp3",
            Container::Flac => "flac",
            Container::Wav => "wav",
            Container::Aac => "aac",
            Container::Other => "other",
        }
    }

    /// `Content-Type` for streaming.
    pub fn mime(&self) -> &'static str {
        let video = self.video.is_some();
        match self.container {
            // QuickTime files are ISO media too; `video/mp4` plays everywhere.
            Container::Mp4 | Container::Mov if video => "video/mp4",
            Container::Mp4 | Container::Mov => "audio/mp4",
            Container::WebM if video => "video/webm",
            Container::WebM => "audio/webm",
            Container::Matroska => "video/x-matroska",
            Container::Ogg if video => "video/ogg",
            Container::Ogg => "audio/ogg",
            Container::Mp3 => "audio/mpeg",
            Container::Flac => "audio/flac",
            Container::Wav => "audio/wav",
            Container::Aac => "audio/aac",
            Container::Other if video => "video/octet-stream",
            Container::Other => "audio/octet-stream",
        }
    }

    /// Extension for the stored blob.
    pub fn extension(&self) -> &'static str {
        match self.container_label() {
            "other" => "bin",
            l => l,
        }
    }

    /// The `compat` column: anything not directly playable needs a conversion.
    pub fn compat(&self) -> &'static str {
        if self.plan == Plan::Ok {
            "ok"
        } else {
            "transcode"
        }
    }

    pub fn has_real_video(&self) -> bool {
        self.video.is_some()
    }
}

// ---- MP4 atoms ------------------------------------------------------------------------

/// Scans the top-level atoms of an ISO media file. `true` when `mdat` comes before `moov`,
/// i.e. a browser would need a second request to the end of the file before playing.
pub fn needs_faststart<R: Read + Seek>(r: &mut R) -> io::Result<bool> {
    let len = r.seek(SeekFrom::End(0))?;
    let mut pos = 0u64;
    let mut seen_mdat = false;
    while pos + 8 <= len {
        r.seek(SeekFrom::Start(pos))?;
        let mut hdr = [0u8; 8];
        r.read_exact(&mut hdr)?;
        let small = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        let (size, header_len) = match small {
            1 => {
                let mut big = [0u8; 8];
                r.read_exact(&mut big)?;
                (u64::from_be_bytes(big), 16)
            }
            0 => (len - pos, 8),
            s => (s, 8),
        };
        if size < header_len {
            break; // corrupt; leave the file alone
        }
        match &hdr[4..8] {
            b"moov" => return Ok(seen_mdat),
            b"mdat" => seen_mdat = true,
            _ => {}
        }
        pos = pos.saturating_add(size);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Cursor;

    fn analyze(v: serde_json::Value) -> Option<Analysis> {
        Analysis::from_probe(&serde_json::from_value(v).unwrap())
    }

    fn av(format: &str, v: Option<(&str, &str)>, a: Option<&str>) -> serde_json::Value {
        let mut streams = vec![];
        if let Some((codec, pix)) = v {
            streams.push(
                json!({ "index": 0, "codec_type": "video", "codec_name": codec,
                "pix_fmt": pix, "width": 1920, "height": 1080,
                "disposition": { "default": 1, "attached_pic": 0 } }),
            );
        }
        if let Some(codec) = a {
            streams.push(
                json!({ "index": 1, "codec_type": "audio", "codec_name": codec,
                "disposition": { "default": 1 } }),
            );
        }
        json!({ "streams": streams, "format": { "format_name": format, "duration": "12.5" } })
    }

    const ISO: &str = "mov,mp4,m4a,3gp,3g2,mj2";
    const MKV: &str = "matroska,webm";

    #[test]
    fn classification() {
        let a = analyze(av(ISO, Some(("h264", "yuv420p")), Some("aac"))).unwrap();
        assert_eq!(
            (a.plan, a.kind(), a.container_label(), a.mime()),
            (Plan::Ok, "video", "mp4", "video/mp4")
        );
        assert_eq!(a.duration, Some(12.5));
        assert_eq!(a.video.as_ref().unwrap().width, Some(1920));

        // HEVC / AC-3 / 10-bit H.264 need a transcode.
        for (v, au) in [
            (("hevc", "yuv420p"), "aac"),
            (("h264", "yuv420p"), "ac3"),
            (("h264", "yuv420p10le"), "aac"),
        ] {
            let a = analyze(av(ISO, Some(v), Some(au))).unwrap();
            assert_eq!(a.plan, Plan::Transcode, "{v:?} {au}");
            assert_eq!(a.compat(), "transcode");
        }

        // MKV: web codecs → remux; VP9/Opus → served as WebM; HEVC → transcode.
        let a = analyze(av(MKV, Some(("h264", "yuv420p")), Some("aac"))).unwrap();
        assert_eq!((a.plan, a.container_label()), (Plan::Remux, "mkv"));
        assert_eq!(a.compat(), "transcode");
        let a = analyze(av(MKV, Some(("vp9", "yuv420p")), Some("opus"))).unwrap();
        assert_eq!(
            (a.plan, a.container_label(), a.mime()),
            (Plan::Ok, "webm", "video/webm")
        );
        let a = analyze(av(MKV, Some(("hevc", "yuv420p")), Some("eac3"))).unwrap();
        assert_eq!(a.plan, Plan::Transcode);
        let a = analyze(av("mpegts", Some(("h264", "yuv420p")), Some("aac"))).unwrap();
        assert_eq!(a.plan, Plan::Remux);
        let a = analyze(av("avi", Some(("mpeg4", "yuv420p")), Some("mp3"))).unwrap();
        assert_eq!(a.plan, Plan::Transcode);

        // Audio.
        for (fmt, codec, label) in [
            ("mp3", "mp3", "mp3"),
            ("ogg", "vorbis", "ogg"),
            ("ogg", "opus", "ogg"),
            ("flac", "flac", "flac"),
            ("wav", "pcm_s16le", "wav"),
            (ISO, "aac", "m4a"),
            (MKV, "opus", "webm"),
        ] {
            let a = analyze(av(fmt, None, Some(codec))).unwrap();
            assert_eq!(
                (a.plan, a.kind(), a.container_label()),
                (Plan::Ok, "audio", label)
            );
        }
        let a = analyze(av("wav", None, Some("pcm_s32be"))).unwrap();
        assert_eq!(a.plan, Plan::Transcode);
        let a = analyze(av(MKV, None, Some("aac"))).unwrap();
        assert_eq!(a.plan, Plan::Remux);

        // QuickTime brand.
        let mut v = av(ISO, Some(("h264", "yuv420p")), Some("aac"));
        v["format"]["tags"] = json!({ "major_brand": "qt  " });
        let a = analyze(v).unwrap();
        assert_eq!(
            (a.container_label(), a.mime(), a.plan),
            ("mov", "video/mp4", Plan::Ok)
        );
    }

    #[test]
    fn cover_art_is_not_video() {
        let v = json!({
            "streams": [
                { "index": 0, "codec_type": "audio", "codec_name": "mp3" },
                { "index": 1, "codec_type": "video", "codec_name": "mjpeg",
                  "disposition": { "attached_pic": 1 } }
            ],
            "format": { "format_name": "mp3", "duration": "180.0" }
        });
        let a = analyze(v).unwrap();
        assert_eq!(a.kind(), "audio");
        assert_eq!(a.cover, Some(1));
        assert_eq!(a.plan, Plan::Ok);

        // A PNG "video" next to audio without the disposition flag is still cover art.
        let v = json!({
            "streams": [
                { "index": 0, "codec_type": "video", "codec_name": "png" },
                { "index": 1, "codec_type": "audio", "codec_name": "flac" }
            ],
            "format": { "format_name": "flac" }
        });
        let a = analyze(v).unwrap();
        assert_eq!((a.kind(), a.cover, a.duration), ("audio", Some(0), None));
    }

    #[test]
    fn rejects_streamless() {
        assert!(analyze(json!({ "streams": [], "format": { "format_name": "tty" } })).is_none());
        let subs_only = json!({ "streams": [
            { "index": 0, "codec_type": "subtitle", "codec_name": "subrip" }
        ]});
        assert!(analyze(subs_only).is_none());
        // A lone image is not media either.
        let image = json!({ "streams": [
            { "index": 0, "codec_type": "video", "codec_name": "png",
              "disposition": { "attached_pic": 1 } }
        ]});
        assert!(analyze(image).is_none());
    }

    #[test]
    fn lists_subtitle_streams() {
        let a = analyze(json!({
            "format": { "format_name": "matroska,webm", "duration": "2.0" },
            "streams": [
                { "index": 0, "codec_type": "video", "codec_name": "h264", "pix_fmt": "yuv420p" },
                { "index": 1, "codec_type": "audio", "codec_name": "aac" },
                { "index": 2, "codec_type": "subtitle", "codec_name": "subrip",
                  "tags": { "language": "per" } },
                { "index": 3, "codec_type": "subtitle", "codec_name": "hdmv_pgs_subtitle",
                  "tags": { "LANGUAGE": "eng", "title": " Signs " } },
                { "index": 4, "codec_type": "subtitle", "codec_name": "ass",
                  "tags": { "title": "" } }
            ]
        }))
        .unwrap();
        assert_eq!(
            a.subtitles,
            [
                SubtitleStream {
                    index: 2,
                    codec: "subrip".into(),
                    language: Some("per".into()),
                    title: None
                },
                SubtitleStream {
                    index: 3,
                    codec: "hdmv_pgs_subtitle".into(),
                    language: Some("eng".into()),
                    title: Some("Signs".into())
                },
                SubtitleStream {
                    index: 4,
                    codec: "ass".into(),
                    language: None,
                    title: None
                },
            ]
        );
        assert_eq!(a.plan, Plan::Remux);
    }

    #[test]
    fn picks_default_streams() {
        let v = json!({ "streams": [
            { "index": 0, "codec_type": "video", "codec_name": "h264", "pix_fmt": "yuv420p" },
            { "index": 1, "codec_type": "audio", "codec_name": "ac3" },
            { "index": 2, "codec_type": "audio", "codec_name": "aac", "disposition": { "default": 1 } }
        ], "format": { "format_name": "matroska,webm" } });
        let a = analyze(v).unwrap();
        assert_eq!(a.audio.unwrap().index, 2);
        assert_eq!(a.plan, Plan::Remux);
    }

    fn atom(kind: &[u8; 4], body: usize) -> Vec<u8> {
        let mut v = ((body + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend(std::iter::repeat_n(0u8, body));
        v
    }

    #[test]
    fn atom_scan() {
        let fast = [atom(b"ftyp", 16), atom(b"moov", 40), atom(b"mdat", 100)].concat();
        assert!(!needs_faststart(&mut Cursor::new(fast)).unwrap());

        let slow = [
            atom(b"ftyp", 16),
            atom(b"free", 0),
            atom(b"mdat", 100),
            atom(b"moov", 40),
        ]
        .concat();
        assert!(needs_faststart(&mut Cursor::new(slow)).unwrap());

        // 64-bit mdat size.
        let mut big = atom(b"ftyp", 16);
        big.extend_from_slice(&1u32.to_be_bytes());
        big.extend_from_slice(b"mdat");
        big.extend_from_slice(&(16u64 + 50).to_be_bytes());
        big.extend(std::iter::repeat_n(0u8, 50));
        big.extend(atom(b"moov", 8));
        assert!(needs_faststart(&mut Cursor::new(big)).unwrap());

        // No moov at all, a zero-size atom ("to end of file"), corrupt sizes: leave alone.
        let none = [atom(b"ftyp", 16), atom(b"mdat", 10)].concat();
        assert!(!needs_faststart(&mut Cursor::new(none)).unwrap());
        let mut to_end = atom(b"ftyp", 16);
        to_end.extend_from_slice(&0u32.to_be_bytes());
        to_end.extend_from_slice(b"mdat");
        to_end.extend(std::iter::repeat_n(0u8, 30));
        assert!(!needs_faststart(&mut Cursor::new(to_end)).unwrap());
        let mut corrupt = atom(b"ftyp", 16);
        corrupt.extend_from_slice(&3u32.to_be_bytes());
        corrupt.extend_from_slice(b"mdat");
        corrupt.extend(atom(b"moov", 8));
        assert!(!needs_faststart(&mut Cursor::new(corrupt)).unwrap());
        assert!(!needs_faststart(&mut Cursor::new(Vec::new())).unwrap());
    }
}
