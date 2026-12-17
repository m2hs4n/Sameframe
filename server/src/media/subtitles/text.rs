//! Subtitle text: decoding uploads to UTF-8 and validating/sanitising WebVTT.

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, UTF_8};

/// Cue texts returned as `preview`.
pub const PREVIEW_CUES: usize = 5;

/// Text decoded from an upload.
#[derive(Debug)]
pub struct Decoded {
    /// UTF-8 with `\n` newlines and no NUL characters.
    pub text: String,
    pub encoding: &'static Encoding,
}

/// An Encoding Standard label (`windows-1256`, `utf-8`, `latin1`…); `None` when unknown.
pub fn encoding_for_label(label: &str) -> Option<&'static Encoding> {
    Encoding::for_label(label.trim().as_bytes())
}

/// Decodes subtitle bytes: `forced` encoding if given; else a BOM (UTF-8, UTF-16LE/BE);
/// else strict UTF-8; else statistical detection (chardetng).
pub fn decode(bytes: &[u8], forced: Option<&'static Encoding>) -> Decoded {
    let (text, encoding) = match forced {
        Some(enc) => {
            // A BOM of the chosen encoding is dropped; anything else is decoded as asked.
            let (text, _) = enc.decode_with_bom_removal(bytes);
            (text.into_owned(), enc)
        }
        None => match Encoding::for_bom(bytes) {
            Some((enc, bom)) => {
                let (text, _) = enc.decode_without_bom_handling(&bytes[bom..]);
                (text.into_owned(), enc)
            }
            None => match std::str::from_utf8(bytes) {
                Ok(s) => (s.to_owned(), UTF_8),
                Err(_) => {
                    let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
                    detector.feed(bytes, true);
                    let enc = detector.guess(None, Utf8Detection::Allow);
                    let (text, _) = enc.decode_without_bom_handling(bytes);
                    (text.into_owned(), enc)
                }
            },
        },
    };
    Decoded {
        text: normalize(&text),
        encoding,
    }
}

/// `\r\n` and lone `\r` → `\n`; NUL characters removed; a leading BOM dropped.
fn normalize(text: &str) -> String {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\0' => {}
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            c => out.push(c),
        }
    }
    out
}

/// A validated WebVTT document reduced to cue timings and text.
#[derive(Debug, PartialEq)]
pub struct Vtt {
    pub text: String,
    pub cues: usize,
    /// The first [`PREVIEW_CUES`] cue texts without markup.
    pub preview: Vec<String>,
}

/// `[hh:]mm:ss.ttt` → milliseconds.
fn parse_timestamp(s: &str) -> Option<u64> {
    let (clock, millis) = s.split_once('.')?;
    if millis.len() != 3 || !millis.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let parts: Vec<&str> = clock.split(':').collect();
    let num = |p: &str, two: bool| -> Option<u64> {
        let ok = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && (!two || p.len() == 2);
        if ok { p.parse().ok() } else { None }
    };
    let (h, m, sec) = match parts.as_slice() {
        [m, s] => (0, num(m, true)?, num(s, true)?),
        [h, m, s] if h.len() >= 2 => (num(h, false)?, num(m, true)?, num(s, true)?),
        _ => return None,
    };
    if m > 59 || sec > 59 || h > 999_999 {
        return None;
    }
    Some(((h * 60 + m) * 60 + sec) * 1000 + millis.parse::<u64>().ok()?)
}

fn format_timestamp(ms: u64) -> String {
    let (h, rest) = (ms / 3_600_000, ms % 3_600_000);
    let (m, rest) = (rest / 60_000, rest % 60_000);
    let (s, ms) = (rest / 1000, rest % 1000);
    format!("{h:02}:{m:02}:{s:02}.{ms:03}")
}

/// `start --> end [settings]` → `(start, end)`; settings are dropped.
fn parse_timing(line: &str) -> Option<(u64, u64)> {
    let (left, right) = line.split_once("-->")?;
    let start = parse_timestamp(left.trim())?;
    let end = parse_timestamp(right.split_whitespace().next()?)?;
    (end >= start).then_some((start, end))
}

/// Cue text without tags, entities decoded, whitespace collapsed per line.
pub fn plain_text(payload: &str) -> String {
    let mut out = String::with_capacity(payload.len());
    let mut in_tag = false;
    for c in payload.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&lrm;", "\u{200e}")
        .replace("&rlm;", "\u{200f}")
        .replace("&amp;", "&");
    out.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Validates WebVTT (as written by ffmpeg) and rebuilds it from cue timings and text only:
/// the header text, `NOTE`/`STYLE`/`REGION` blocks, cue identifiers and cue settings are
/// dropped. `None` when it is not WebVTT or holds no cue.
pub fn sanitize_vtt(raw: &str) -> Option<Vtt> {
    let raw = normalize(raw);
    let first = raw.lines().next()?;
    let rest = first.strip_prefix("WEBVTT")?;
    if !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let mut out = String::from("WEBVTT\n");
    let mut cues = 0usize;
    let mut preview = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    let mut header = true;
    let mut flush = |block: &mut Vec<&str>, header: &mut bool| {
        let lines = std::mem::take(block);
        if std::mem::take(header) || lines.is_empty() {
            return;
        }
        let first = lines[0].trim_start();
        if ["NOTE", "STYLE", "REGION"].iter().any(|k| {
            first == *k
                || first.starts_with(&format!("{k} "))
                || first.starts_with(&format!("{k}\t"))
        }) {
            return;
        }
        // The timing line is first, or second after a cue identifier.
        let Some(t) = lines.iter().take(2).position(|l| l.contains("-->")) else {
            return;
        };
        let Some((start, end)) = parse_timing(lines[t]) else {
            return;
        };
        let payload: Vec<String> = lines[t + 1..]
            .iter()
            .map(|l| l.trim_end().replace("-->", "->"))
            .collect();
        let payload = payload.join("\n");
        let payload = payload.trim_matches('\n');
        if payload.trim().is_empty() {
            return;
        }
        out.push('\n');
        out.push_str(&format_timestamp(start));
        out.push_str(" --> ");
        out.push_str(&format_timestamp(end));
        out.push('\n');
        out.push_str(payload);
        out.push('\n');
        cues += 1;
        if preview.len() < PREVIEW_CUES {
            preview.push(plain_text(payload));
        }
    };
    for line in raw.lines() {
        if line.trim().is_empty() {
            flush(&mut block, &mut header);
        } else {
            block.push(line);
        }
    }
    flush(&mut block, &mut header);
    (cues > 0).then_some(Vtt {
        text: out,
        cues,
        preview,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERSIAN: &str = "سلام دنیا! این یک زیرنویس فارسی است که برای آزمایش تشخیص \
        خودکار رمزگذاری نوشته شده. گربه‌ها و پرنده‌ها در باغ بازی می‌کنند و ژاله \
        چای می‌نوشد. پدرم گفت که فردا به کتابخانه می‌رویم تا چند کتاب تازه بگیریم.";

    fn srt(text: &str) -> String {
        format!("1\r\n00:00:01,000 --> 00:00:03,000\r\n{text}\r\n\r\n")
    }

    #[test]
    fn decodes_windows_1256_persian_without_a_hint() {
        // Windows-1256 has no Persian yeh (U+06CC); Persian files written in it use the
        // Arabic yeh (U+064A), as real-world subtitles do.
        let src = srt(&PERSIAN.replace('\u{6cc}', "\u{64a}"));
        let (bytes, _, unmappable) = encoding_rs::WINDOWS_1256.encode(&src);
        assert!(!unmappable);
        assert!(std::str::from_utf8(&bytes).is_err());
        let d = decode(&bytes, None);
        assert_eq!(d.encoding, encoding_rs::WINDOWS_1256);
        assert_eq!(d.text, src.replace("\r\n", "\n"));
    }

    #[test]
    fn decodes_boms_and_utf8() {
        let src = srt(PERSIAN);
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(src.as_bytes());
        let d = decode(&bytes, None);
        assert_eq!(d.encoding, UTF_8);
        assert_eq!(d.text, src.replace("\r\n", "\n"));

        let mut le = vec![0xFF, 0xFE];
        le.extend(src.encode_utf16().flat_map(u16::to_le_bytes));
        let d = decode(&le, None);
        assert_eq!(d.encoding, encoding_rs::UTF_16LE);
        assert_eq!(d.text, src.replace("\r\n", "\n"));

        let mut be = vec![0xFE, 0xFF];
        be.extend(src.encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(decode(&be, None).encoding, encoding_rs::UTF_16BE);

        let d = decode(src.as_bytes(), None);
        assert_eq!(d.encoding, UTF_8);
        assert!(d.text.contains("گربه‌ها"));
    }

    #[test]
    fn forced_encoding_and_cleanup() {
        let (bytes, _, _) = encoding_rs::WINDOWS_1256.encode("سلام");
        // Forcing Windows-1252 gives mojibake, which is what the user asked for.
        let d = decode(&bytes, encoding_for_label("windows-1252"));
        assert_eq!(d.encoding, encoding_rs::WINDOWS_1252);
        assert_ne!(d.text, "سلام");
        let d = decode(&bytes, encoding_for_label(" Windows-1256 "));
        assert_eq!(d.text, "سلام");
        assert_eq!(
            encoding_for_label("latin1"),
            Some(encoding_rs::WINDOWS_1252)
        );
        assert_eq!(encoding_for_label("klingon"), None);
        let d = decode(b"a\0b\r\nc\rd", None);
        assert_eq!(d.text, "ab\nc\nd");
    }

    #[test]
    fn timestamps() {
        assert_eq!(parse_timestamp("00:01.500"), Some(1500));
        assert_eq!(parse_timestamp("01:02:03.004"), Some(3_723_004));
        assert_eq!(parse_timestamp("100:00:00.000"), Some(360_000_000));
        for bad in [
            "1:02.000",
            "00:60.000",
            "00:01,000",
            "00:01.50",
            "x",
            "1:00:00.000",
        ] {
            assert_eq!(parse_timestamp(bad), None, "{bad}");
        }
        assert_eq!(format_timestamp(3_723_004), "01:02:03.004");
    }

    #[test]
    fn sanitizes_vtt() {
        let raw = "WEBVTT - from ffmpeg\r\nKind: captions\r\n\r\n\
            NOTE a comment\r\nwith --> arrows\r\n\r\n\
            STYLE\r\n::cue { color: red }\r\n\r\n\
            REGION\r\nid:r1\r\n\r\n\
            cue-1\r\n00:01.000 --> 00:02.500 align:start position:10%\r\n<i>Hello</i> &amp; welcome\r\nsecond line\r\n\r\n\
            00:00:03.000 --> 00:00:04.000\r\n\r\n\
            00:00:05.000 --> 00:00:04.000\r\nbackwards\r\n\r\n\
            garbage block\r\n\r\n\
            00:00:06.000 --> 00:00:07.000\r\nan --> arrow\r\n";
        let v = sanitize_vtt(raw).unwrap();
        assert_eq!(v.cues, 2);
        assert_eq!(
            v.text,
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.500\n<i>Hello</i> &amp; welcome\nsecond line\n\n\
             00:00:06.000 --> 00:00:07.000\nan -> arrow\n"
        );
        assert_eq!(v.preview, ["Hello & welcome\nsecond line", "an -> arrow"]);
        // Sanitising is idempotent.
        assert_eq!(sanitize_vtt(&v.text).unwrap().text, v.text);
    }

    #[test]
    fn rejects_non_vtt_and_empty() {
        assert_eq!(sanitize_vtt(""), None);
        assert_eq!(sanitize_vtt("WEBVTT\n\n"), None);
        assert_eq!(
            sanitize_vtt("WEBVTTX\n\n00:01.000 --> 00:02.000\nhi\n"),
            None
        );
        assert_eq!(
            sanitize_vtt("1\n00:00:01,000 --> 00:00:02,000\nhi\n"),
            None,
            "SRT is not WebVTT"
        );
        assert_eq!(
            sanitize_vtt("WEBVTT\n\n#EXTM3U\n#EXT-X-TARGETDURATION:10\nhttp://x/a.ts\n"),
            None
        );
        let many: String = (0..8)
            .map(|i| format!("\n00:00:0{i}.000 --> 00:00:0{i}.500\n<b>cue {i}</b>\n"))
            .collect();
        let v = sanitize_vtt(&format!("\u{feff}WEBVTT\n{many}")).unwrap();
        assert_eq!(v.cues, 8);
        assert_eq!(v.preview.len(), PREVIEW_CUES);
        assert_eq!(v.preview[0], "cue 0");
    }
}
