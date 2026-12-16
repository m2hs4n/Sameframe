//! URL classification and YouTube metadata (ARCHITECTURE §7, PROTOCOL §2.5).
//!
//! Classification is purely syntactic: the given host is never contacted, so there is no
//! SSRF surface. The only outbound request is YouTube's oEmbed endpoint on a fixed host.

use std::time::Duration;

use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::room::protocol::{MediaKind, MediaSource};

pub(crate) const AUDIO_EXT: &[&str] = &[
    "mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "wav", "weba",
];
const VIDEO_EXT: &[&str] = &["mp4", "m4v", "webm", "mov", "ogv", "mkv"];
/// Whole oEmbed exchange (connect, response and body); adding a link never waits longer.
const OEMBED_TIMEOUT: Duration = Duration::from_secs(3);
/// Title of YouTube media until a real one is known (oEmbed, or the player's `meta`).
pub const YOUTUBE_PLACEHOLDER_TITLE: &str = "YouTube video";
/// Longest accepted media link (raw, and after normalisation), in bytes.
pub const MAX_URL_LEN: usize = 2048;

/// What `POST /media/resolve` returns inside `media`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedMedia {
    pub source: MediaSource,
    pub kind: MediaKind,
    pub url: String,
    #[serde(rename = "ref")]
    pub ref_: Option<String>,
    pub title: String,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
}

/// Syntactic classification of a URL.
#[derive(Debug, Clone, PartialEq)]
pub struct Classified {
    pub media: ResolvedMedia,
    /// `false` for links that do not look like a media file (may not play).
    pub embeddable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InvalidUrl(pub &'static str);

/// Classifies `raw` without any network access.
pub fn classify(raw: &str) -> Result<Classified, InvalidUrl> {
    let raw = raw.trim();
    if raw.len() > MAX_URL_LEN {
        return Err(InvalidUrl("That link is too long."));
    }
    let url = Url::parse(raw).map_err(|_| InvalidUrl("That is not a valid link."))?;
    // Normalisation (percent-encoding, punycode) can make a link longer.
    if url.as_str().len() > MAX_URL_LEN {
        return Err(InvalidUrl("That link is too long."));
    }
    if !matches!(url.scheme(), "http" | "https") {
        return Err(InvalidUrl("Only http and https links are supported."));
    }
    let Some(host) = url.host_str() else {
        return Err(InvalidUrl("That is not a valid link."));
    };
    if !url.username().is_empty() || url.password().is_some() {
        return Err(InvalidUrl("Links with credentials are not supported."));
    }

    if let Some(id) = youtube_id(&url) {
        return Ok(Classified {
            media: ResolvedMedia {
                source: MediaSource::Youtube,
                kind: MediaKind::Video,
                url: format!("https://www.youtube.com/watch?v={id}"),
                thumbnail: Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")),
                ref_: Some(id),
                title: YOUTUBE_PLACEHOLDER_TITLE.into(),
                duration: None,
            },
            embeddable: true,
        });
    }

    let last_segment = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or("");
    let ext = last_segment
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let title = file_title(last_segment).unwrap_or_else(|| host.to_owned());

    let (source, kind, embeddable) = if ext == "m3u8" {
        (MediaSource::Hls, MediaKind::Video, true)
    } else if AUDIO_EXT.contains(&ext.as_str()) {
        (MediaSource::Direct, MediaKind::Audio, true)
    } else if VIDEO_EXT.contains(&ext.as_str()) {
        (MediaSource::Direct, MediaKind::Video, true)
    } else {
        (MediaSource::Direct, MediaKind::Video, false)
    };
    Ok(Classified {
        media: ResolvedMedia {
            source,
            kind,
            url: url.to_string(),
            ref_: None,
            title,
            thumbnail: None,
            duration: None,
        },
        embeddable,
    })
}

/// A human title from the last path segment: decoded, extension stripped.
fn file_title(segment: &str) -> Option<String> {
    let decoded = percent_decode_str(segment).decode_utf8_lossy();
    let stem = decoded
        .rsplit_once('.')
        .map_or(decoded.as_ref(), |(s, _)| s);
    let t: String = stem
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect();
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

fn valid_yt_id(s: &str) -> bool {
    s.len() == 11
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Extracts the video id from the common YouTube URL shapes.
pub fn youtube_id(url: &Url) -> Option<String> {
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let mut segs = url.path_segments()?.filter(|s| !s.is_empty());
    let id = match host {
        "youtu.be" => segs.next()?.to_owned(),
        "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
            match segs.next()? {
                "watch" => url
                    .query_pairs()
                    .find(|(k, _)| k == "v")
                    .map(|(_, v)| v.into_owned())?,
                "shorts" | "embed" | "live" | "v" | "e" => segs.next()?.to_owned(),
                _ => return None,
            }
        }
        _ => return None,
    };
    valid_yt_id(&id).then_some(id)
}

#[derive(Deserialize)]
struct OEmbed {
    title: Option<String>,
}

/// Classifies `raw` and, for YouTube, fills the title from oEmbed (best effort). The
/// thumbnail never depends on oEmbed: it is always `i.ytimg.com/vi/<id>/hqdefault.jpg`,
/// and a failed lookup leaves the placeholder title for the player to replace (`meta`).
pub async fn resolve(http: &reqwest::Client, raw: &str) -> Result<Classified, InvalidUrl> {
    let mut c = classify(raw)?;
    if c.media.source == MediaSource::Youtube
        && let Some(meta) = youtube_oembed(http, &c.media.url).await
        && let Some(t) = meta.title.filter(|t| !t.trim().is_empty())
    {
        c.media.title = t.trim().chars().take(300).collect();
    }
    Ok(c)
}

/// Fetches oEmbed data. Always from `www.youtube.com`, never a user-supplied host.
async fn youtube_oembed(http: &reqwest::Client, canonical: &str) -> Option<OEmbed> {
    let mut endpoint = Url::parse("https://www.youtube.com/oembed").expect("static url");
    endpoint
        .query_pairs_mut()
        .append_pair("url", canonical)
        .append_pair("format", "json");
    let res = match http.get(endpoint).timeout(OEMBED_TIMEOUT).send().await {
        Ok(r) => r,
        Err(e) => {
            tracing::debug!(error = %e, "YouTube oEmbed request failed");
            return None;
        }
    };
    if !res.status().is_success() {
        tracing::debug!(status = %res.status(), "YouTube oEmbed refused");
        return None;
    }
    res.json().await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(u: &str) -> (MediaSource, MediaKind, bool) {
        let c = classify(u).unwrap();
        (c.media.source, c.media.kind, c.embeddable)
    }

    #[test]
    fn youtube_shapes() {
        for u in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?feature=share&v=dQw4w9WgXcQ&t=10",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=x",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
            "https://www.youtube.com/live/dQw4w9WgXcQ?feature=share",
            "http://www.youtube.com/v/dQw4w9WgXcQ",
        ] {
            let c = classify(u).unwrap();
            assert_eq!(c.media.source, MediaSource::Youtube, "{u}");
            assert_eq!(c.media.ref_.as_deref(), Some("dQw4w9WgXcQ"));
            assert_eq!(c.media.url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
            assert_eq!(c.media.title, "YouTube video");
            assert!(c.embeddable);
        }
    }

    #[test]
    fn not_youtube() {
        // Bad id length, other paths, look-alike hosts fall through to direct links.
        for u in [
            "https://www.youtube.com/watch?v=short",
            "https://www.youtube.com/channel/UC123",
            "https://youtube.com.evil.example/watch?v=dQw4w9WgXcQ",
            "https://notyoutube.com/watch?v=dQw4w9WgXcQ",
        ] {
            assert_eq!(
                src(u),
                (MediaSource::Direct, MediaKind::Video, false),
                "{u}"
            );
        }
    }

    #[test]
    fn extensions() {
        assert_eq!(
            src("https://cdn.example.com/live/master.M3U8?token=1"),
            (MediaSource::Hls, MediaKind::Video, true)
        );
        for e in AUDIO_EXT {
            assert_eq!(
                src(&format!("https://x.example/a/song.{e}")),
                (MediaSource::Direct, MediaKind::Audio, true)
            );
        }
        for e in VIDEO_EXT {
            assert_eq!(
                src(&format!("https://x.example/a/movie.{e}")),
                (MediaSource::Direct, MediaKind::Video, true)
            );
        }
        assert_eq!(
            src("https://vimeo.com/12345"),
            (MediaSource::Direct, MediaKind::Video, false)
        );
    }

    #[test]
    fn titles() {
        let c = classify("https://x.example/files/My%20Holiday%20Film.mp4").unwrap();
        assert_eq!(c.media.title, "My Holiday Film");
        let c = classify("https://x.example/").unwrap();
        assert_eq!(c.media.title, "x.example");
        assert_eq!(c.media.ref_, None);
        assert_eq!(c.media.thumbnail, None);
    }

    #[test]
    fn rejects_non_http() {
        for u in [
            "ftp://x/y.mp4",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "not a url",
            "",
            "https://user:pw@x.example/a.mp4",
        ] {
            assert!(classify(u).is_err(), "{u}");
        }
    }

    #[tokio::test]
    async fn youtube_survives_failed_oembed() {
        // Every request goes to a closed local port, so the lookup fails fast and offline.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all("http://127.0.0.1:9").unwrap())
            .build()
            .unwrap();
        let started = std::time::Instant::now();
        let c = resolve(&http, "https://youtu.be/dQw4w9WgXcQ")
            .await
            .unwrap();
        assert!(started.elapsed() <= OEMBED_TIMEOUT + Duration::from_secs(1));
        assert_eq!(c.media.source, MediaSource::Youtube);
        assert_eq!(c.media.title, YOUTUBE_PLACEHOLDER_TITLE);
        assert_eq!(
            c.media.thumbnail.as_deref(),
            Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg")
        );
        assert!(OEMBED_TIMEOUT <= Duration::from_secs(4));
    }

    #[test]
    fn caps_link_length() {
        let base = "https://x.example/";
        let ok = format!("{base}{}", "a".repeat(MAX_URL_LEN - base.len()));
        assert!(classify(&ok).is_ok());
        let long = format!("{base}{}", "a".repeat(MAX_URL_LEN - base.len() + 1));
        assert_eq!(classify(&long).unwrap_err().0, "That link is too long.");
        // Short raw input that grows past the cap when percent-encoded.
        let encoded = format!("{base}{}", "é".repeat(MAX_URL_LEN / 4));
        assert!(encoded.len() <= MAX_URL_LEN);
        assert!(classify(&encoded).is_err());
    }
}
