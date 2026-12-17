//! Subtitle languages: BCP 47 validation, ISO 639-2 mapping, names, and guessing the
//! language from a file name (`Film.fa.srt`, `Film.en-US.forced.srt`, `Film.per.srt`).

/// `(BCP 47 primary tag, ISO 639-2 codes (B and T), English name)`.
const LANGUAGES: &[(&str, &[&str], &str)] = &[
    ("af", &["afr"], "Afrikaans"),
    ("am", &["amh"], "Amharic"),
    ("ar", &["ara"], "Arabic"),
    ("az", &["aze"], "Azerbaijani"),
    ("be", &["bel"], "Belarusian"),
    ("bg", &["bul"], "Bulgarian"),
    ("bn", &["ben"], "Bengali"),
    ("bo", &["tib", "bod"], "Tibetan"),
    ("bs", &["bos"], "Bosnian"),
    ("ca", &["cat"], "Catalan"),
    ("ckb", &["ckb"], "Central Kurdish"),
    ("cs", &["cze", "ces"], "Czech"),
    ("cy", &["wel", "cym"], "Welsh"),
    ("da", &["dan"], "Danish"),
    ("de", &["ger", "deu"], "German"),
    ("el", &["gre", "ell"], "Greek"),
    ("en", &["eng"], "English"),
    ("eo", &["epo"], "Esperanto"),
    ("es", &["spa"], "Spanish"),
    ("et", &["est"], "Estonian"),
    ("eu", &["baq", "eus"], "Basque"),
    ("fa", &["per", "fas"], "Persian"),
    ("fi", &["fin"], "Finnish"),
    ("fil", &["fil"], "Filipino"),
    ("fr", &["fre", "fra"], "French"),
    ("ga", &["gle"], "Irish"),
    ("gl", &["glg"], "Galician"),
    ("gu", &["guj"], "Gujarati"),
    ("he", &["heb"], "Hebrew"),
    ("hi", &["hin"], "Hindi"),
    ("hr", &["hrv", "scr"], "Croatian"),
    ("hu", &["hun"], "Hungarian"),
    ("hy", &["arm", "hye"], "Armenian"),
    ("id", &["ind"], "Indonesian"),
    ("is", &["ice", "isl"], "Icelandic"),
    ("it", &["ita"], "Italian"),
    ("ja", &["jpn"], "Japanese"),
    ("ka", &["geo", "kat"], "Georgian"),
    ("kk", &["kaz"], "Kazakh"),
    ("km", &["khm"], "Khmer"),
    ("kn", &["kan"], "Kannada"),
    ("ko", &["kor"], "Korean"),
    ("ku", &["kur"], "Kurdish"),
    ("ky", &["kir"], "Kyrgyz"),
    ("lo", &["lao"], "Lao"),
    ("lt", &["lit"], "Lithuanian"),
    ("lv", &["lav"], "Latvian"),
    ("mk", &["mac", "mkd"], "Macedonian"),
    ("ml", &["mal"], "Malayalam"),
    ("mn", &["mon"], "Mongolian"),
    ("mr", &["mar"], "Marathi"),
    ("ms", &["may", "msa"], "Malay"),
    ("mt", &["mlt"], "Maltese"),
    ("my", &["bur", "mya"], "Burmese"),
    ("nb", &["nob"], "Norwegian Bokmål"),
    ("ne", &["nep"], "Nepali"),
    ("nl", &["dut", "nld"], "Dutch"),
    ("nn", &["nno"], "Norwegian Nynorsk"),
    ("no", &["nor"], "Norwegian"),
    ("pa", &["pan"], "Punjabi"),
    ("pl", &["pol"], "Polish"),
    ("ps", &["pus"], "Pashto"),
    ("pt", &["por"], "Portuguese"),
    ("ro", &["rum", "ron"], "Romanian"),
    ("ru", &["rus"], "Russian"),
    ("si", &["sin"], "Sinhala"),
    ("sk", &["slo", "slk"], "Slovak"),
    ("sl", &["slv"], "Slovenian"),
    ("so", &["som"], "Somali"),
    ("sq", &["alb", "sqi"], "Albanian"),
    ("sr", &["srp"], "Serbian"),
    ("sv", &["swe"], "Swedish"),
    ("sw", &["swa"], "Swahili"),
    ("ta", &["tam"], "Tamil"),
    ("te", &["tel"], "Telugu"),
    ("tg", &["tgk"], "Tajik"),
    ("th", &["tha"], "Thai"),
    ("tk", &["tuk"], "Turkmen"),
    ("tl", &["tgl"], "Tagalog"),
    ("tr", &["tur"], "Turkish"),
    ("tt", &["tat"], "Tatar"),
    ("ug", &["uig"], "Uyghur"),
    ("uk", &["ukr"], "Ukrainian"),
    ("ur", &["urd"], "Urdu"),
    ("uz", &["uzb"], "Uzbek"),
    ("vi", &["vie"], "Vietnamese"),
    ("yi", &["yid"], "Yiddish"),
    ("yue", &["yue"], "Cantonese"),
    ("zh", &["chi", "zho"], "Chinese"),
    ("zu", &["zul"], "Zulu"),
];

/// Longest language tag accepted.
pub const MAX_TAG_LEN: usize = 35;
/// Label length in characters.
pub const MAX_LABEL_CHARS: usize = 80;

/// Maps an ISO 639-2 code (`per`, `fas`, `eng`, `fre`…) to a BCP 47 tag; `None` when
/// unknown or not a language (`und`, `zxx`, `mul`, `mis`).
pub fn from_iso639_2(code: &str) -> Option<&'static str> {
    let code = code.trim().to_ascii_lowercase();
    LANGUAGES
        .iter()
        .find(|(_, codes, _)| codes.contains(&code.as_str()))
        .map(|(tag, _, _)| *tag)
}

/// The English name of a tag's language (`fa-IR` → `Persian`).
pub fn name(tag: &str) -> Option<&'static str> {
    let primary = tag.split('-').next()?.to_ascii_lowercase();
    LANGUAGES
        .iter()
        .find(|(t, _, _)| *t == primary)
        .map(|(_, _, n)| *n)
}

fn known_primary(primary: &str) -> Option<&'static str> {
    let p = primary.to_ascii_lowercase();
    // Codes some sites still use for Hebrew, Indonesian and Yiddish.
    let p = match p.as_str() {
        "iw" => "he",
        "in" => "id",
        "ji" => "yi",
        other => other,
    };
    LANGUAGES
        .iter()
        .find(|(t, _, _)| *t == p)
        .map(|(t, _, _)| *t)
        .or_else(|| from_iso639_2(p))
}

/// Validates a BCP 47 tag syntactically and normalises its case (`PT-br` → `pt-BR`,
/// `zh-hant` → `zh-Hant`). At most [`MAX_TAG_LEN`] characters.
pub fn normalize_tag(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > MAX_TAG_LEN || !raw.is_ascii() {
        return None;
    }
    let subtags: Vec<&str> = raw.split('-').collect();
    if subtags
        .iter()
        .any(|s| s.is_empty() || s.len() > 8 || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return None;
    }
    let primary = subtags[0];
    let private_only = primary.eq_ignore_ascii_case("x");
    // A 2–3 letter language (the registered 5–8 letter ones are not used for subtitles),
    // or `x-…` private use.
    let primary_ok = private_only || (2..=3).contains(&primary.len());
    if !primary_ok || !primary.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut out = vec![primary.to_ascii_lowercase()];
    // After a singleton (`-x-`, `-u-`…) everything is extension/private text.
    let mut in_extension = private_only;
    let mut needs_subtag = private_only;
    for s in &subtags[1..] {
        if s.len() == 1 {
            if needs_subtag && !in_extension {
                return None;
            }
            in_extension = true;
            needs_subtag = true;
            out.push(s.to_ascii_lowercase());
            continue;
        }
        needs_subtag = false;
        let alpha = s.bytes().all(|b| b.is_ascii_alphabetic());
        let formatted = if in_extension {
            s.to_ascii_lowercase()
        } else if s.len() == 4 && alpha {
            // Script: title case.
            let lower = s.to_ascii_lowercase();
            lower[..1].to_ascii_uppercase() + &lower[1..]
        } else if s.len() == 2 && alpha {
            s.to_ascii_uppercase()
        } else {
            s.to_ascii_lowercase()
        };
        out.push(formatted);
    }
    if needs_subtag {
        return None;
    }
    Some(out.join("-"))
}

/// A user-supplied label: trimmed, 1–80 characters, no control characters.
pub fn validate_label(raw: &str) -> Result<String, &'static str> {
    let l = raw.trim();
    if l.is_empty() || l.chars().count() > MAX_LABEL_CHARS || l.chars().any(char::is_control) {
        Err("Labels must be 1–80 characters without control characters.")
    } else {
        Ok(l.to_owned())
    }
}

/// Markers in subtitle file names that are not languages.
const FLAGS: &[&str] = &[
    "forced",
    "sdh",
    "cc",
    "default",
    "full",
    "sub",
    "subs",
    "subtitle",
    "subtitles",
    "hearing",
    "impaired",
    "signs",
    "songs",
    "srt",
    "vtt",
    "ass",
    "ssa",
];

/// A tag from one dot-separated part of a file name, if it names a known language.
fn part_language(part: &str) -> Option<String> {
    let part = part.trim().replace('_', "-");
    if let Some((tag, _, _)) = LANGUAGES
        .iter()
        .find(|(_, _, n)| n.eq_ignore_ascii_case(&part))
    {
        return Some((*tag).to_owned());
    }
    if part.eq_ignore_ascii_case("farsi") {
        return Some("fa".into());
    }
    let tag = normalize_tag(&part)?;
    let mut subtags = tag.splitn(2, '-');
    let primary = known_primary(subtags.next()?)?;
    Some(match subtags.next() {
        Some(rest) => format!("{primary}-{rest}"),
        None => primary.to_owned(),
    })
}

/// Guesses the language from a subtitle file name: the last dot-separated part before the
/// extension that names a language, skipping markers such as `forced` or `sdh`. The first
/// part (the film's own name) is never taken as a language.
pub fn guess_from_filename(filename: &str) -> Option<String> {
    let stem = super::super::names::stem(filename.rsplit(['/', '\\']).next()?);
    let parts: Vec<&str> = stem.split('.').collect();
    if parts.len() < 2 {
        return None;
    }
    for part in parts[1..].iter().rev() {
        if FLAGS.iter().any(|f| f.eq_ignore_ascii_case(part)) {
            continue;
        }
        return part_language(part);
    }
    None
}

/// Default label: the language's name, else `fallback` (cut to the label limit).
pub fn default_label(language: Option<&str>, fallback: &str) -> String {
    if let Some(n) = language.and_then(name) {
        return n.to_owned();
    }
    let cleaned: String = fallback
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_LABEL_CHARS)
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        "Subtitles".to_owned()
    } else {
        cleaned.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso639_2_mapping() {
        assert_eq!(from_iso639_2("per"), Some("fa"));
        assert_eq!(from_iso639_2("fas"), Some("fa"));
        assert_eq!(from_iso639_2("ENG"), Some("en"));
        assert_eq!(from_iso639_2("fre"), Some("fr"));
        assert_eq!(from_iso639_2("ger"), Some("de"));
        assert_eq!(from_iso639_2("chi"), Some("zh"));
        assert_eq!(from_iso639_2("fil"), Some("fil"));
        assert_eq!(from_iso639_2("und"), None);
        assert_eq!(from_iso639_2("zxx"), None);
        assert_eq!(from_iso639_2(""), None);
        assert_eq!(name("fa-IR"), Some("Persian"));
        assert_eq!(name("en"), Some("English"));
        assert_eq!(name("qq"), None);
    }

    #[test]
    fn tags() {
        assert_eq!(normalize_tag("en").as_deref(), Some("en"));
        assert_eq!(normalize_tag("PT-br").as_deref(), Some("pt-BR"));
        assert_eq!(normalize_tag("zh-hant-tw").as_deref(), Some("zh-Hant-TW"));
        assert_eq!(normalize_tag("es-419").as_deref(), Some("es-419"));
        assert_eq!(normalize_tag("de-CH-1996").as_deref(), Some("de-CH-1996"));
        assert_eq!(normalize_tag("en-x-sdh").as_deref(), Some("en-x-sdh"));
        assert_eq!(normalize_tag("x-klingon").as_deref(), Some("x-klingon"));
        for bad in [
            "",
            "e",
            "english-language",
            "en--us",
            "en_US",
            "en-",
            "-en",
            "1en",
            "en-x",
            "fa ir",
            "فا",
            "en-abcdefghi",
        ] {
            assert_eq!(normalize_tag(bad), None, "{bad}");
        }
        assert_eq!(
            normalize_tag(&format!("en-{}", "x-aaaaaaaa".repeat(4))),
            None
        );
    }

    #[test]
    fn labels() {
        assert_eq!(validate_label("  English  ").unwrap(), "English");
        assert_eq!(validate_label("فارسی (SDH)").unwrap(), "فارسی (SDH)");
        assert!(validate_label("   ").is_err());
        assert!(validate_label("a\u{7}b").is_err());
        assert!(validate_label(&"x".repeat(81)).is_err());
        assert!(validate_label(&"ف".repeat(80)).is_ok());
        assert_eq!(default_label(Some("fa"), "Film.fa"), "Persian");
        assert_eq!(default_label(None, "Film"), "Film");
        assert_eq!(default_label(None, ""), "Subtitles");
        assert_eq!(default_label(None, &"y".repeat(100)).chars().count(), 80);
    }

    #[test]
    fn guesses_from_file_names() {
        let g = |n: &str| guess_from_filename(n);
        assert_eq!(g("Film.fa.srt").as_deref(), Some("fa"));
        assert_eq!(g("Film.en-US.forced.srt").as_deref(), Some("en-US"));
        assert_eq!(g("Film.per.srt").as_deref(), Some("fa"));
        assert_eq!(g("Film.eng.SDH.srt").as_deref(), Some("en"));
        assert_eq!(g("Film.2019.1080p.pt_BR.srt").as_deref(), Some("pt-BR"));
        assert_eq!(g("Film.Persian.srt").as_deref(), Some("fa"));
        assert_eq!(g("Film.farsi.ass").as_deref(), Some("fa"));
        assert_eq!(g("sub.zh-Hans.vtt").as_deref(), Some("zh-Hans"));
        assert_eq!(g("sub.iw.vtt").as_deref(), Some("he"));
        assert_eq!(g("Film.srt"), None);
        assert_eq!(g("fa.srt"), None);
        assert_eq!(g("Film.1080p.srt"), None);
        assert_eq!(g("Film.xx.srt"), None);
        assert_eq!(g("dir/Film.forced.srt"), None);
    }
}
