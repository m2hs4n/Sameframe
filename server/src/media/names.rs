//! Display names of library items (PROTOCOL §2.6: 1–200 chars, no `/`, `\` or control
//! characters) and file extensions. Display names never become paths on disk.

pub const MAX_NAME_CHARS: usize = 200;

fn forbidden(c: char) -> bool {
    c == '/' || c == '\\' || c.is_control()
}

/// Validates a user-supplied name; returns it trimmed.
pub fn validate_name(raw: &str) -> Result<String, &'static str> {
    let n = raw.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME_CHARS || n.chars().any(forbidden) {
        Err("Names must be 1–200 characters without '/', '\\' or control characters.")
    } else {
        Ok(n.to_owned())
    }
}

/// Turns arbitrary text (e.g. a video title) into a valid name: forbidden characters become
/// spaces, whitespace runs collapse, the result is cut to fit `max` characters.
pub fn sanitize_name(raw: &str, max: usize, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if forbidden(c) { ' ' } else { c })
        .collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = joined.chars().take(max).collect();
    let cut = cut.trim();
    if cut.is_empty() || cut == "." || cut == ".." {
        fallback.to_owned()
    } else {
        cut.to_owned()
    }
}

/// The lowercase extension of `name` if it is short and alphanumeric (`movie.MKV` → `mkv`).
pub fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    let ok = !stem.is_empty()
        && (1..=8).contains(&ext.len())
        && ext.bytes().all(|b| b.is_ascii_alphanumeric());
    ok.then(|| ext.to_ascii_lowercase())
}

/// `name` without its extension (`"Holiday.mp4"` → `"Holiday"`).
pub fn stem(name: &str) -> &str {
    match extension(name) {
        Some(ext) => &name[..name.len() - ext.len() - 1],
        None => name,
    }
}

/// `name` with its extension replaced by (or extended with) `ext`, within the length limit.
pub fn with_extension(name: &str, ext: &str) -> String {
    let base = stem(name);
    let room = MAX_NAME_CHARS.saturating_sub(ext.chars().count() + 1);
    let base: String = base.chars().take(room).collect();
    format!("{}.{ext}", base.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation() {
        assert_eq!(validate_name("  Holiday.mp4 ").unwrap(), "Holiday.mp4");
        assert!(validate_name("").is_err());
        assert!(validate_name("   ").is_err());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name("a\\b").is_err());
        assert!(validate_name("a\nb").is_err());
        assert!(validate_name(&"é".repeat(200)).is_ok());
        assert!(validate_name(&"é".repeat(201)).is_err());
    }

    #[test]
    fn sanitising() {
        assert_eq!(
            sanitize_name("AC/DC: \tLive\n at  Donington", 200, "x"),
            "AC DC: Live at Donington"
        );
        assert_eq!(sanitize_name("\u{7}/\\", 200, "Download"), "Download");
        assert_eq!(sanitize_name("..", 200, "Download"), "Download");
        assert_eq!(sanitize_name("abcdef", 3, "x"), "abc");
        let s = sanitize_name(&"ü".repeat(500), 196, "x");
        assert_eq!(s.chars().count(), 196);
        assert!(validate_name(&s).is_ok());
    }

    #[test]
    fn extensions() {
        assert_eq!(extension("movie.MKV").as_deref(), Some("mkv"));
        assert_eq!(extension("a.tar.gz").as_deref(), Some("gz"));
        assert_eq!(extension("noext"), None);
        assert_eq!(extension(".hidden"), None);
        assert_eq!(extension("weird.ext with space"), None);
        assert_eq!(stem("Holiday.mp4"), "Holiday");
        assert_eq!(stem("Holiday"), "Holiday");
        assert_eq!(stem("v1.2 final"), "v1.2 final");
        assert_eq!(with_extension("Holiday.mkv", "mp4"), "Holiday.mp4");
        assert_eq!(with_extension("Holiday", "mp4"), "Holiday.mp4");
        let long = with_extension(&"x".repeat(200), "mp4");
        assert_eq!(long.chars().count(), 200);
        assert!(long.ends_with(".mp4"));
    }
}
