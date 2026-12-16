//! Tiny real media files made with the local `ffmpeg`, and a fake `yt-dlp`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Whether `ffmpeg` and `ffprobe` are on `PATH`. Media tests skip themselves otherwise.
pub fn ffmpeg_available() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|bin| {
        Command::new(bin)
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

/// Returns `false` (after a notice) when media tests cannot run here.
pub fn media_tests_enabled(test: &str) -> bool {
    let ok = ffmpeg_available();
    if !ok {
        eprintln!("skipping {test}: ffmpeg/ffprobe not installed");
    }
    ok
}

fn ffmpeg(args: &[&str], out: &Path) {
    let status = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .arg(out)
        .status()
        .expect("running ffmpeg");
    assert!(
        status.success(),
        "ffmpeg failed to create {}",
        out.display()
    );
}

const AV_INPUT: &[&str] = &[
    "-f",
    "lavfi",
    "-i",
    "testsrc=duration=2:size=320x240:rate=10",
    "-f",
    "lavfi",
    "-i",
    "sine=duration=2",
    "-c:v",
    "libx264",
    "-pix_fmt",
    "yuv420p",
    "-c:a",
    "aac",
    "-shortest",
];

/// H.264 + AAC in Matroska (exercises the automatic remux).
pub fn mkv(dir: &Path) -> PathBuf {
    let out = dir.join("sample.mkv");
    ffmpeg(AV_INPUT, &out);
    out
}

/// H.264 + AAC MP4 with the `moov` atom at the end (ffmpeg's default; exercises faststart).
pub fn mp4_moov_at_end(dir: &Path) -> PathBuf {
    let out = dir.join("sample.mp4");
    ffmpeg(AV_INPUT, &out);
    out
}

/// H.264 + AAC in MPEG-TS (an HLS segment).
pub fn ts(dir: &Path) -> PathBuf {
    let out = dir.join("segment.ts");
    ffmpeg(AV_INPUT, &out);
    out
}

/// Audio only (AAC in M4A).
pub fn m4a(dir: &Path) -> PathBuf {
    let out = dir.join("sample.m4a");
    ffmpeg(
        &["-f", "lavfi", "-i", "sine=duration=2", "-c:a", "aac"],
        &out,
    );
    out
}

/// Top-level MP4 atom types in file order.
pub fn top_level_atoms(bytes: &[u8]) -> Vec<String> {
    let mut atoms = Vec::new();
    let mut pos = 0usize;
    while pos + 8 <= bytes.len() {
        let size = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        atoms.push(String::from_utf8_lossy(&bytes[pos + 4..pos + 8]).into_owned());
        let size = match size {
            1 => u64::from_be_bytes(bytes[pos + 8..pos + 16].try_into().unwrap()) as usize,
            0 => bytes.len() - pos,
            s => s,
        };
        if size < 8 {
            break;
        }
        pos += size;
    }
    atoms
}

/// Writes a fake `yt-dlp` into `dir` that understands just what Matinee passes it.
///
/// URL keywords: `unsupported` fails; `audio` probes as audio-only; `notvideo` probes as a
/// video but "downloads" an audio file; `slow` reports progress for a minute.
pub fn fake_ytdlp(dir: &Path, video: &Path, audio: &Path) -> PathBuf {
    let script = format!(
        r#"#!/bin/sh
VIDEO='{video}'
AUDIO='{audio}'
url=""; out=""; dump=0
while [ $# -gt 0 ]; do
  case "$1" in
    --version) echo "2099.01.01"; exit 0;;
    --dump-single-json) dump=1;;
    -o) shift; out="$1";;
    -f|--progress-template|--merge-output-format|--max-filesize) shift;;
    --) shift; url="$1";;
  esac
  shift
done
case "$url" in *unsupported*) echo "ERROR: [generic] Unsupported URL: $url" >&2; exit 1;; esac
if [ "$dump" = 1 ]; then
  case "$url" in
    *audio*) echo '{{"title":"Some Song","extractor_key":"Fake","formats":[{{"format_id":"a","vcodec":"none"}}]}}';;
    *) echo '{{"title":"Fake: Video/Title","duration":2,"thumbnail":"https://img.example/t.jpg","extractor_key":"Fake","formats":[{{"format_id":"v","vcodec":"avc1"}}],"format_id":"v","filesize":1000}}';;
  esac
  exit 0
fi
case "$url" in
  *slow*) i=0; while [ $i -lt 600 ]; do echo "MATINEE_PROGRESS|$i|1000|NA|100|5|v"; sleep 0.1; i=$((i+1)); done;;
esac
echo "MATINEE_PROGRESS|500|1000|NA|1000|1|v"
sleep 0.6
echo "MATINEE_PROGRESS|1000|1000|NA|1000|0|v"
dest=$(printf '%s' "$out" | sed 's/%(ext)s/mp4/')
case "$url" in
  *notvideo*) cp "$AUDIO" "$dest";;
  *) cp "$VIDEO" "$dest";;
esac
"#,
        video = video.display(),
        audio = audio.display(),
    );
    let path = dir.join("fake-yt-dlp");
    std::fs::write(&path, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}
