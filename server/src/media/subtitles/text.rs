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
/// else strict UTF-8; else a legacy encoding, see [`detect_legacy`]. `language` is the
/// track's BCP 47 tag (given or guessed from the file name), used as a hint.
pub fn decode(bytes: &[u8], forced: Option<&'static Encoding>, language: Option<&str>) -> Decoded {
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
                    let enc = detect_legacy(bytes, language);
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

/// Languages commonly written in Arabic script; their legacy subtitles are Windows-1256.
const ARABIC_SCRIPT: &[&str] = &[
    "ar", "fa", "prs", "ur", "ps", "ckb", "ku", "ug", "sd", "ks", "azb", "bal", "glk", "lrc", "mzn",
];

/// Language → a country TLD that steers chardetng to the language's legacy encodings.
/// Languages missing here (Western European and others) get no hint.
const TLD_HINTS: &[(&[&str], &str)] = &[
    (
        &["ru", "uk", "be", "bg", "mk", "kk", "ky", "tg", "mn"],
        "ru",
    ),
    (&["el"], "gr"),
    (&["he", "iw", "yi"], "il"),
    (&["tr", "az"], "tr"),
    (&["ja"], "jp"),
    (&["ko"], "kr"),
    (&["th"], "th"),
    (&["vi"], "vn"),
    (&["zh"], "cn"),
    (&["cs"], "cz"),
    (&["sk"], "sk"),
    (&["pl"], "pl"),
    (&["hu"], "hu"),
    (&["hr", "bs"], "hr"),
    (&["sl"], "si"),
    (&["ro"], "ro"),
    (&["lt"], "lt"),
    (&["lv"], "lv"),
];

fn primary_subtag(tag: &str) -> String {
    tag.split('-')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// The chardetng TLD hint for a language tag (`zh-Hant`/`zh-TW` → Traditional Chinese).
fn tld_hint(tag: &str) -> Option<&'static str> {
    let primary = primary_subtag(tag);
    if primary == "zh" {
        let traditional = tag
            .split('-')
            .skip(1)
            .any(|s| ["hant", "tw", "hk", "mo"].contains(&s.to_ascii_lowercase().as_str()));
        return Some(if traditional { "tw" } else { "cn" });
    }
    TLD_HINTS
        .iter()
        .find(|(langs, _)| langs.contains(&primary.as_str()))
        .map(|(_, tld)| *tld)
}

fn is_arabic_letter(c: char) -> bool {
    matches!(c, '\u{0620}'..='\u{064A}' | '\u{066E}'..='\u{06D3}' | '\u{06D5}' | '\u{06FA}'..='\u{06FC}')
}

/// Harakat, superscript alef, ZWNJ and ZWJ: parts of an Arabic-script word.
fn is_arabic_mark(c: char) -> bool {
    matches!(
        c,
        '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{200C}' | '\u{200D}'
    )
}

/// Non-ASCII punctuation found in Windows-1256 Arabic-script text: Arabic comma, semicolon
/// and question mark, NBSP, guillemets, typographic quotes and dashes, ellipsis, LRM/RLM.
fn is_arabic_text_punct(c: char) -> bool {
    matches!(
        c,
        '\u{060C}' | '\u{061B}' | '\u{061F}' | '\u{00A0}' | '«' | '»' | '\u{2018}'
            ..='\u{201E}' | '\u{2013}' | '\u{2014}' | '\u{2026}' | '\u{200E}' | '\u{200F}'
    )
}

/// Words of `text`: maximal runs of letters and Arabic marks.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphabetic() || is_arabic_mark(c)))
        .filter(|w| !w.is_empty())
}

/// More Arabic-script letters than other non-ASCII letters (the check behind a language hint).
fn mostly_arabic(text: &str) -> bool {
    let arabic = text.chars().filter(|&c| is_arabic_letter(c)).count();
    let other = text
        .chars()
        .filter(|&c| !c.is_ascii() && c.is_alphabetic() && !is_arabic_letter(c))
        .count();
    arabic > other
}

/// Reads as Arabic-script text and nothing else: at least one Arabic-script word, every
/// word either plain ASCII or Arabic-script only, and every other non-ASCII character
/// punctuation of [`is_arabic_text_punct`]. Western, Cyrillic, Greek or CJK text read as
/// Windows-1256 yields Latin accented letters, symbols or words mixing ASCII and Arabic
/// letters, so this does not hold for them.
fn pure_arabic(text: &str) -> bool {
    let stray = text.chars().any(|c| {
        !c.is_ascii() && !c.is_alphabetic() && !is_arabic_mark(c) && !is_arabic_text_punct(c)
    });
    if stray {
        return false;
    }
    let mut arabic_words = 0;
    for w in words(text) {
        if w.is_ascii() {
            continue;
        }
        if !w.chars().all(|c| is_arabic_letter(c) || is_arabic_mark(c)) {
            return false;
        }
        arabic_words += usize::from(w.chars().any(is_arabic_letter));
    }
    arabic_words > 0
}

/// A word mixing Arabic letters with non-ASCII Latin letters (`لàم`): how genuine
/// ISO-8859-6 Arabic reads as Windows-1256, whose 0xE0–0xFF mixes both.
fn mixes_arabic_and_latin(text: &str) -> bool {
    words(text).any(|w| {
        w.chars().any(is_arabic_letter)
            && w.chars()
                .any(|c| !c.is_ascii() && c.is_alphabetic() && !is_arabic_letter(c))
    })
}

fn decode_1256(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    encoding_rs::WINDOWS_1256
        .decode_without_bom_handling(bytes)
        .0
}

/// The legacy encoding of bytes that are not UTF-8, by this order of evidence:
///
/// 1. A language written in Arabic script → Windows-1256, provided the text then reads
///    mostly as Arabic script with no word mixing Arabic and Latin letters (it has no
///    unmapped bytes, so that is the only test it can fail).
/// 2. chardetng, with a TLD hint for languages in [`TLD_HINTS`].
/// 3. Short input gives chardetng too few letters to tell Windows-1256 from its
///    neighbours, so its answer is corrected where the code tables decide:
///    - ISO-8859-6 is kept only when its reading is clean (no unassigned byte, no C1
///      control) and the Windows-1256 reading mixes Latin and Arabic letters in a word;
///      otherwise Windows-1256 (bytes such as پ 0x81, چ 0x8D, ژ 0x8E, گ 0x90, ک 0x98,
///      ZWNJ 0x9D are C1 controls in ISO-8859-6, 0xDB–0xDF and 0xF3–0xFF unassigned).
///    - Without a TLD hint, any other answer yields to Windows-1256 when the bytes read as
///      pure Arabic-script text in it (see [`pure_arabic`]).
///    - ISO-8859-13 → Windows-1257 when C1 bytes occur: the two share 0xA0–0xFF except
///      four quotation marks, and 1257 assigns the C1 bytes that ISO leaves as controls.
fn detect_legacy(bytes: &[u8], language: Option<&str>) -> &'static Encoding {
    use encoding_rs::WINDOWS_1256;

    let arabic_hint = language.is_some_and(|l| ARABIC_SCRIPT.contains(&primary_subtag(l).as_str()));
    if arabic_hint {
        // `windows-1256` maps every byte; still decode strictly, so a future table change
        // cannot slip replacement characters through.
        if let Some(text) = WINDOWS_1256.decode_without_bom_handling_and_without_replacement(bytes)
            && mostly_arabic(&text)
            && !mixes_arabic_and_latin(&text)
        {
            return WINDOWS_1256;
        }
    }
    let tld = language.and_then(tld_hint);
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    let guess = detector.guess(tld.map(str::as_bytes), Utf8Detection::Allow);
    correct_guess(guess, bytes, tld.is_some())
}

/// Step 3 of [`detect_legacy`]: corrects chardetng's `guess` by the code tables.
fn correct_guess(guess: &'static Encoding, bytes: &[u8], hinted: bool) -> &'static Encoding {
    use encoding_rs::{ISO_8859_6, ISO_8859_13, WINDOWS_1256, WINDOWS_1257};

    if guess == ISO_8859_6 {
        let (iso, iso_errors) = ISO_8859_6.decode_without_bom_handling(bytes);
        let iso_clean = !iso_errors && !iso.chars().any(|c| ('\u{80}'..='\u{9f}').contains(&c));
        return if iso_clean && mixes_arabic_and_latin(&decode_1256(bytes)) {
            ISO_8859_6
        } else {
            WINDOWS_1256
        };
    }
    if guess != WINDOWS_1256 && !hinted && pure_arabic(&decode_1256(bytes)) {
        return WINDOWS_1256;
    }
    if guess == ISO_8859_13 && bytes.iter().any(|b| (0x80..=0x9F).contains(b)) {
        let c1_assigned = bytes
            .iter()
            .filter(|b| (0x80..=0x9F).contains(*b))
            .all(|&b| {
                let byte = [b];
                let (s, bad) = WINDOWS_1257.decode_without_bom_handling(&byte);
                !bad && !s.chars().any(char::is_control)
            });
        if c1_assigned {
            return WINDOWS_1257;
        }
    }
    guess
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
        let d = decode(&bytes, None, None);
        assert_eq!(d.encoding, encoding_rs::WINDOWS_1256);
        assert_eq!(d.text, src.replace("\r\n", "\n"));
    }

    #[test]
    fn decodes_boms_and_utf8() {
        let src = srt(PERSIAN);
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(src.as_bytes());
        let d = decode(&bytes, None, None);
        assert_eq!(d.encoding, UTF_8);
        assert_eq!(d.text, src.replace("\r\n", "\n"));

        let mut le = vec![0xFF, 0xFE];
        le.extend(src.encode_utf16().flat_map(u16::to_le_bytes));
        let d = decode(&le, None, None);
        assert_eq!(d.encoding, encoding_rs::UTF_16LE);
        assert_eq!(d.text, src.replace("\r\n", "\n"));

        let mut be = vec![0xFE, 0xFF];
        be.extend(src.encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(decode(&be, None, None).encoding, encoding_rs::UTF_16BE);

        let d = decode(src.as_bytes(), None, None);
        assert_eq!(d.encoding, UTF_8);
        assert!(d.text.contains("گربه‌ها"));
    }

    #[test]
    fn forced_encoding_and_cleanup() {
        let (bytes, _, _) = encoding_rs::WINDOWS_1256.encode("سلام");
        // Forcing Windows-1252 gives mojibake, which is what the user asked for.
        let d = decode(&bytes, encoding_for_label("windows-1252"), None);
        assert_eq!(d.encoding, encoding_rs::WINDOWS_1252);
        assert_ne!(d.text, "سلام");
        let d = decode(&bytes, encoding_for_label(" Windows-1256 "), None);
        assert_eq!(d.text, "سلام");
        assert_eq!(
            encoding_for_label("latin1"),
            Some(encoding_rs::WINDOWS_1252)
        );
        assert_eq!(encoding_for_label("klingon"), None);
        let d = decode(b"a\0b\r\nc\rd", None, None);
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

    /// An SRT file of `cues`, CRLF line ends, two seconds apart.
    fn srt_of(cues: &[&str]) -> String {
        cues.iter()
            .enumerate()
            .map(|(i, t)| {
                let s = i * 2;
                format!(
                    "{}\r\n00:00:{s:02},000 --> 00:00:{:02},500\r\n{t}\r\n\r\n",
                    i + 1,
                    s + 1
                )
            })
            .collect()
    }

    /// `src` in `enc`; every character must be mappable.
    fn encoded(enc: &'static Encoding, src: &str) -> Vec<u8> {
        let (bytes, _, unmappable) = enc.encode(src);
        assert!(!unmappable, "{src}");
        assert!(std::str::from_utf8(&bytes).is_err(), "{src} is ASCII");
        bytes.into_owned()
    }

    fn chardetng_alone(bytes: &[u8]) -> &'static Encoding {
        let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
        detector.feed(bytes, true);
        detector.guess(None, Utf8Detection::Allow)
    }

    /// Short Persian/Arabic files as Windows-1256 (Persian yeh spelled U+064A).
    const SHORT_ARABIC_SCRIPT: &[&[&str]] = &[
        // Two cues: chardetng alone answers ISO-8859-6.
        &["خانه در", "دوست زيرنويس!"],
        // Two cues: chardetng alone answers windows-1252.
        &["سلام سلام", "که که!"],
        // One cue, one word.
        &["ممنونم"],
        // Digits and punctuation mixed in.
        &["ساعت 10:30 است، باشه؟", "- 2 تا چاي… «لطفا»"],
        // Arabic.
        &["مرحبا بك في البيت", "شكرا جزيلا"],
        // Mostly timestamps, four words and ZWNJ.
        &["...", "-", "گربه‌ها", "?!", "پدر ژاله", "...", "چه؟"],
    ];

    #[test]
    fn short_windows_1256_files_decode_with_or_without_a_hint() {
        // The reproduction: alone, chardetng misreads short Arabic-script text.
        let iso = encoded(encoding_rs::WINDOWS_1256, &srt_of(SHORT_ARABIC_SCRIPT[0]));
        assert_eq!(chardetng_alone(&iso), encoding_rs::ISO_8859_6);
        let w = encoded(encoding_rs::WINDOWS_1256, &srt_of(SHORT_ARABIC_SCRIPT[1]));
        assert_eq!(chardetng_alone(&w), encoding_rs::WINDOWS_1252);

        for cues in SHORT_ARABIC_SCRIPT {
            let src = srt_of(cues);
            let bytes = encoded(encoding_rs::WINDOWS_1256, &src);
            for hint in [
                None,
                Some("fa"),
                Some("fa-IR"),
                Some("ar"),
                Some("ur"),
                Some("ckb"),
            ] {
                let d = decode(&bytes, None, hint);
                assert_eq!(d.encoding, encoding_rs::WINDOWS_1256, "{cues:?} {hint:?}");
                assert_eq!(d.text, src.replace("\r\n", "\n"));
            }
        }
    }

    #[test]
    fn sweep_of_short_persian_files_without_a_hint() {
        // Two-cue files from word pairs: chardetng alone gets several percent wrong.
        let words: Vec<String> = "سلام دنیا این یک زیرنویس فارسی است که برای آزمایش تشخیص \
            خودکار رمزگذاری نوشته شده گربه‌ها و پرنده‌ها در باغ بازی می‌کنند ژاله چای من تو \
            او ما شما آنها خوب بد نه بله کجا چرا چی برو بیا خانه مادر پدر دوست دارم ممنون \
            خداحافظ آره باشه لطفا عزیزم کمک"
            .split_whitespace()
            .map(|w| w.replace('\u{6cc}', "\u{64a}"))
            .collect();
        let n = words.len();
        let (mut wrong_alone, mut total) = (0, 0);
        for i in 0..n {
            for j in 0..n {
                let b = format!("{} {}!", words[(i + 7) % n], words[(j * 3 + 7) % n]);
                let src = srt_of(&[&format!("{} {}", words[i], words[j]), &b]);
                let bytes = encoded(encoding_rs::WINDOWS_1256, &src);
                total += 1;
                wrong_alone += usize::from(chardetng_alone(&bytes) != encoding_rs::WINDOWS_1256);
                assert_eq!(
                    decode(&bytes, None, None).encoding,
                    encoding_rs::WINDOWS_1256,
                    "{src}"
                );
            }
        }
        assert!(wrong_alone > total / 100, "{wrong_alone}/{total}");
    }

    #[test]
    fn long_windows_1256_file_is_unchanged() {
        let text = PERSIAN.replace('\u{6cc}', "\u{64a}");
        let lines: Vec<&str> = text
            .split(['.', '!'])
            .filter(|l| !l.trim().is_empty())
            .collect();
        let cues: Vec<&str> = (0..24).map(|i| lines[i % lines.len()].trim()).collect();
        let src = srt_of(&cues);
        let bytes = encoded(encoding_rs::WINDOWS_1256, &src);
        assert_eq!(chardetng_alone(&bytes), encoding_rs::WINDOWS_1256);
        for hint in [None, Some("fa"), Some("en")] {
            let d = decode(&bytes, None, hint);
            assert_eq!(d.encoding, encoding_rs::WINDOWS_1256);
            assert_eq!(d.text, src.replace("\r\n", "\n"));
        }
    }

    #[test]
    fn short_files_in_other_scripts() {
        use encoding_rs::*;
        /// `(encoding, cues, language hints)`.
        type Case = (
            &'static Encoding,
            &'static [&'static str],
            &'static [Option<&'static str>],
        );
        let cases: &[Case] = &[
            (
                WINDOWS_1252,
                &["Ça va très bien, merci.", "Où est la gare ? Déjà là."],
                &[None, Some("fr")],
            ),
            (
                WINDOWS_1252,
                &["Das Mädchen grüßt.", "Schön!"],
                &[None, Some("de")],
            ),
            (
                WINDOWS_1252,
                &["¿Sí? ¡Vamos!", "Mañana, señor."],
                &[None, Some("es")],
            ),
            (
                WINDOWS_1251,
                &["Привет, как дела?", "Пойдём домой."],
                &[None, Some("ru")],
            ),
            (WINDOWS_1251, &["Добрий день!", "Дякую."], &[Some("uk")]),
            (
                WINDOWS_1253,
                &["Καλημέρα!", "Ευχαριστώ πολύ."],
                &[Some("el")],
            ),
            (
                WINDOWS_1254,
                &["Günaydın, nasılsın?", "Teşekkür ederim."],
                &[Some("tr")],
            ),
            (
                WINDOWS_1255,
                &["שלום, מה שלומך?", "תודה רבה."],
                &[Some("he")],
            ),
            (
                WINDOWS_1250,
                &["Dobrý den, jak se máš?", "Děkuji."],
                &[Some("cs")],
            ),
            (
                SHIFT_JIS,
                &["こんにちは、元気ですか？", "ありがとう。"],
                &[Some("ja")],
            ),
            (
                GBK,
                &["你好，你好吗？", "谢谢你。"],
                &[Some("zh"), Some("zh-Hans")],
            ),
            (
                BIG5,
                &["你好，你好嗎？", "謝謝你。"],
                &[Some("zh-TW"), Some("zh-Hant")],
            ),
            (
                EUC_KR,
                &["안녕하세요, 잘 지내세요?", "감사합니다."],
                &[Some("ko")],
            ),
        ];
        for (enc, cues, hints) in cases {
            let src = srt_of(cues);
            let bytes = encoded(enc, &src);
            for hint in *hints {
                // The label may differ where two encodings agree on these bytes
                // (Greek here reads the same in ISO-8859-7 and Windows-1253).
                let d = decode(&bytes, None, *hint);
                assert_eq!(
                    d.text,
                    src.replace("\r\n", "\n"),
                    "{hint:?} {}",
                    d.encoding.name()
                );
            }
        }
    }

    #[test]
    fn hints_never_override_bom_utf8_or_forced() {
        let src = srt_of(&["خانه در", "دوست زيرنويس!"]);
        let d = decode(src.as_bytes(), None, Some("fa"));
        assert_eq!(d.encoding, UTF_8);
        let mut bom = vec![0xFF, 0xFE];
        bom.extend(src.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(
            decode(&bom, None, Some("fa")).encoding,
            encoding_rs::UTF_16LE
        );
        let bytes = encoded(encoding_rs::WINDOWS_1256, &src);
        let forced = decode(&bytes, Some(encoding_rs::WINDOWS_1252), Some("fa"));
        assert_eq!(forced.encoding, encoding_rs::WINDOWS_1252);
        let forced = decode(&bytes, Some(encoding_rs::ISO_8859_6), None);
        assert_eq!(forced.encoding, encoding_rs::ISO_8859_6);
    }

    #[test]
    fn arabic_hint_needs_arabic_text() {
        // A Latin text named `.fa` is left to the detector.
        let src = srt_of(&["Ça va très bien, merci.", "Où est la gare ? Déjà là."]);
        let bytes = encoded(encoding_rs::WINDOWS_1252, &src);
        assert_eq!(
            decode(&bytes, None, Some("fa")).encoding,
            encoding_rs::WINDOWS_1252
        );
    }

    #[test]
    fn genuine_iso_8859_6_is_kept_without_a_hint() {
        // chardetng's own ISO-8859-6 sample: its Windows-1256 reading mixes Latin letters
        // into Arabic words.
        let src = srt_of(&["هذا هو اختبار ترميز الأحرف."]);
        let bytes = encoded(encoding_rs::ISO_8859_6, &src);
        let d = decode(&bytes, None, None);
        assert_eq!(d.encoding, encoding_rs::ISO_8859_6);
        assert_eq!(d.text, src.replace("\r\n", "\n"));
        assert!(mixes_arabic_and_latin(&decode_1256(&bytes)));
    }

    #[test]
    fn code_table_corrections() {
        use encoding_rs::*;
        // Persian letters at 0x81..0x9F are C1 controls in ISO-8859-6.
        let persian = encoded(WINDOWS_1256, "پدر چاي ژاله گربه کتاب");
        assert_eq!(correct_guess(ISO_8859_6, &persian, false), WINDOWS_1256);
        assert_eq!(correct_guess(ISO_8859_6, &persian, true), WINDOWS_1256);
        assert_eq!(correct_guess(WINDOWS_1252, &persian, false), WINDOWS_1256);
        // A TLD hint is trusted for non-ISO-8859-6 answers.
        assert_eq!(correct_guess(WINDOWS_1252, &persian, true), WINDOWS_1252);
        // Latin text is never pulled to Windows-1256.
        let fr = encoded(WINDOWS_1252, "Ça va très bien, déjà là");
        assert_eq!(correct_guess(WINDOWS_1252, &fr, false), WINDOWS_1252);
        let ru = encoded(WINDOWS_1251, "мне ну Привет");
        assert_eq!(correct_guess(WINDOWS_1251, &ru, false), WINDOWS_1251);
        // ISO-8859-13 with C1 bytes (“ ” in Windows-1257) is Windows-1257.
        let lt = encoded(WINDOWS_1257, "„Ačiū“ – labai “ačiū”");
        assert_eq!(correct_guess(ISO_8859_13, &lt, false), WINDOWS_1257);
        let lt = encoded(ISO_8859_13, "Ačiū labai");
        assert_eq!(correct_guess(ISO_8859_13, &lt, false), ISO_8859_13);
    }

    #[test]
    fn script_checks() {
        assert!(pure_arabic("سلام، دنيا! 12 «گربه‌ها» ok"));
        assert!(!pure_arabic("no arabic here"));
        assert!(!pure_arabic("سلامok"));
        assert!(!pure_arabic("سلام très"));
        assert!(!pure_arabic("سلام ±"));
        assert!(!pure_arabic("سلام \u{85}"));
        assert!(mixes_arabic_and_latin("لàم"));
        assert!(!mixes_arabic_and_latin("لام très"));
        assert!(mostly_arabic("سلام très"));
        assert!(!mostly_arabic("très ça سل"));
    }

    #[test]
    fn tld_hints() {
        assert_eq!(tld_hint("ru"), Some("ru"));
        assert_eq!(tld_hint("uk-UA"), Some("ru"));
        assert_eq!(tld_hint("EL"), Some("gr"));
        assert_eq!(tld_hint("zh"), Some("cn"));
        assert_eq!(tld_hint("zh-Hant-TW"), Some("tw"));
        assert_eq!(tld_hint("zh-HK"), Some("tw"));
        assert_eq!(tld_hint("ja"), Some("jp"));
        assert_eq!(tld_hint("fa"), None);
        assert_eq!(tld_hint("en"), None);
        assert_eq!(tld_hint("fr-CA"), None);
        // Every hint is a lower-case two-letter TLD, as chardetng requires.
        for (_, tld) in TLD_HINTS {
            assert!(tld.len() == 2 && tld.bytes().all(|b| b.is_ascii_lowercase()));
        }
    }
}
