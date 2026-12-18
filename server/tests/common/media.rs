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

/// H.264 + AAC in Matroska with two SubRip streams: Persian (`per`, no title) and English
/// (`eng`, titled "English (SDH)").
pub fn mkv_with_subtitles(dir: &Path) -> PathBuf {
    let fa = dir.join("in.fa.srt");
    let en = dir.join("in.en.srt");
    std::fs::write(&fa, "1\n00:00:00,200 --> 00:00:01,000\nسلام دنیا\n\n").unwrap();
    std::fs::write(
        &en,
        "1\n00:00:00,200 --> 00:00:01,000\nHello <i>world</i>\n\n2\n00:00:01,000 --> 00:00:01,800\nBye\n\n",
    )
    .unwrap();
    let out = dir.join("subbed.mkv");
    let mut args: Vec<&str> = AV_INPUT[..AV_INPUT.len() - 7].to_vec();
    let (fa, en) = (fa.to_str().unwrap(), en.to_str().unwrap());
    args.extend([
        "-i", fa, "-i", en, "-map", "0:v", "-map", "1:a", "-map", "2:s", "-map", "3:s",
    ]);
    // `-shortest` would end the file with the shortest subtitle stream.
    args.extend([
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-t", "2",
    ]);
    args.extend([
        "-c:s",
        "srt",
        "-metadata:s:s:0",
        "language=per",
        "-metadata:s:s:1",
        "language=eng",
        "-metadata:s:s:1",
        "title=English (SDH)",
    ]);
    ffmpeg(&args, &out);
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

/// Writes a fake `yt-dlp` into `dir` that understands just what Sameframe passes it.
///
/// URL keywords: `unsupported` fails; `audio` probes as audio-only; `notvideo` probes as a
/// video but "downloads" an audio file; `slow` reports progress for a minute; `subs` writes
/// a Persian (`fa.vtt`), an English (`en-US.srt`) and an unusable (`xx.ttml`) subtitle when asked to (`--write-subs`);
/// `failsubs` fails whenever subtitles are asked for.
pub fn fake_ytdlp(dir: &Path, video: &Path, audio: &Path) -> PathBuf {
    let script = format!(
        r#"#!/bin/sh
VIDEO='{video}'
AUDIO='{audio}'
url=""; out=""; subout=""; subs=0; dump=0
while [ $# -gt 0 ]; do
  case "$1" in
    --version) echo "2099.01.01"; exit 0;;
    --dump-single-json) dump=1;;
    --write-subs) subs=1;;
    -o) shift; case "$1" in subtitle:*) subout="${{1#subtitle:}}";; *) out="$1";; esac;;
    -f|--progress-template|--merge-output-format|--max-filesize|--sub-langs|--sub-format|--convert-subs) shift;;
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
  *slow*) i=0; while [ $i -lt 600 ]; do echo "SAMEFRAME_PROGRESS|$i|1000|NA|100|5|v"; sleep 0.1; i=$((i+1)); done;;
esac
echo "SAMEFRAME_PROGRESS|500|1000|NA|1000|1|v"
sleep 0.6
echo "SAMEFRAME_PROGRESS|1000|1000|NA|1000|0|v"
if [ "$subs" = 1 ]; then
  case "$url" in
    *failsubs*) echo "ERROR: Unable to download video subtitles for 'fa': HTTP Error 404" >&2; exit 1;;
    *subs*)
      mkdir -p "$(dirname "$subout")"
      printf 'WEBVTT\n\n00:00:00.200 --> 00:00:01.000\n\330\263\331\204\330\247\331\205\n' > "$(printf '%s' "$subout" | sed 's/%(ext)s/fa.vtt/')"
      printf '1\r\n00:00:00,200 --> 00:00:01,000\r\nHello\r\n' > "$(printf '%s' "$subout" | sed 's/%(ext)s/en-US.srt/')"
      printf 'not subtitles' > "$(printf '%s' "$subout" | sed 's/%(ext)s/xx.ttml/')";;
  esac
fi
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
