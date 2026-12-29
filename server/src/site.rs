//! Site settings (PRODUCTION §8): one JSON document in `settings` under the key `site`.
//! `PATCH /admin/site` merges into it; `GET /site` publishes the public part as `SiteInfo`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::SqlitePool;

use crate::db;
use crate::db::plans::Plan;
use crate::error::{ApiError, ApiResult};
use crate::media::resolve;
use crate::room::protocol::MediaSource;
use crate::state::AppState;

pub const SETTINGS_KEY: &str = "site";
pub const GITHUB_URL: &str = "https://github.com/m2hs4n/Sameframe";
pub const DEMO_SEATS: (i64, i64) = (1, 10);

/// The medium of the demo room.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DemoMedia {
    Url {
        url: String,
    },
    File {
        #[serde(rename = "fileId")]
        file_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Demo {
    pub enabled: bool,
    pub media: Option<DemoMedia>,
    pub seats: i64,
}

impl Default for Demo {
    fn default() -> Self {
        Self {
            enabled: false,
            media: None,
            seats: 2,
        }
    }
}

/// The `SiteSettings` wire type and stored document. Fields missing in a stored document
/// take their defaults, so later versions can add settings without a migration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SiteSettings {
    pub site_name: String,
    pub tagline: String,
    pub hero_title: String,
    pub hero_text: String,
    pub show_github: bool,
    pub contact: String,
    pub signup_open: bool,
    pub manual_payments: bool,
    pub payment_instructions: String,
    pub demo: Demo,
    pub terms: String,
    pub privacy: String,
    pub guest_links: bool,
}

impl Default for SiteSettings {
    fn default() -> Self {
        Self {
            site_name: "Sameframe".into(),
            tagline: "Watch together, in sync.".into(),
            hero_title: String::new(),
            hero_text: String::new(),
            show_github: true,
            contact: String::new(),
            signup_open: true,
            manual_payments: true,
            payment_instructions: String::new(),
            demo: Demo::default(),
            terms: String::new(),
            privacy: String::new(),
            guest_links: false,
        }
    }
}

impl SiteSettings {
    /// A demo medium is set and the demo is switched on.
    pub fn demo_available(&self) -> bool {
        self.demo.enabled && self.demo.media.is_some()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Payments {
    pub manual: bool,
    pub stripe: bool,
}

/// The `SiteInfo` wire type (`GET /site`, public).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteInfo {
    pub mode: crate::config::Mode,
    pub edition: &'static str,
    pub version: &'static str,
    pub password_min_length: usize,
    pub site_name: String,
    pub tagline: String,
    pub hero_title: String,
    pub hero_text: String,
    pub show_github: bool,
    pub github_url: &'static str,
    pub contact: String,
    pub signup_open: bool,
    pub demo: bool,
    pub has_terms: bool,
    pub has_privacy: bool,
    pub payments: Payments,
    pub plans: Vec<Plan>,
    /// Room owners may use public links: the site setting in private mode; in production
    /// mode `true` (the owner's plan decides).
    pub guest_links: bool,
}

/// The stored settings (defaults when none are stored or the document is unreadable).
pub async fn load(db: &SqlitePool) -> sqlx::Result<SiteSettings> {
    let Some(raw) = db::settings::get(db, SETTINGS_KEY).await? else {
        return Ok(SiteSettings::default());
    };
    Ok(serde_json::from_str(&raw).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "unreadable site settings; using the defaults");
        SiteSettings::default()
    }))
}

pub async fn save(db: &SqlitePool, s: &SiteSettings) -> sqlx::Result<()> {
    let raw = serde_json::to_string(s).expect("settings serialise");
    db::settings::put(db, SETTINGS_KEY, &raw).await
}

pub async fn info(state: &AppState) -> ApiResult<SiteInfo> {
    let s = load(&state.db).await?;
    let production = state.config.mode.is_production();
    let plans = if production {
        db::plans::list_visible(&state.db)
            .await?
            .iter()
            .map(|p| p.to_api(None))
            .collect()
    } else {
        Vec::new()
    };
    Ok(SiteInfo {
        mode: state.config.mode,
        edition: crate::config::EDITION,
        version: env!("CARGO_PKG_VERSION"),
        password_min_length: state.config.password_min_length,
        demo: s.demo_available(),
        has_terms: !s.terms.is_empty(),
        has_privacy: !s.privacy.is_empty(),
        payments: Payments {
            manual: production && s.manual_payments,
            stripe: production && state.config.stripe_enabled(),
        },
        signup_open: production && s.signup_open,
        guest_links: production || s.guest_links,
        github_url: GITHUB_URL,
        site_name: s.site_name,
        tagline: s.tagline,
        hero_title: s.hero_title,
        hero_text: s.hero_text,
        show_github: s.show_github,
        contact: s.contact,
        plans,
    })
}

fn field<T: serde::de::DeserializeOwned>(name: &str, v: Value) -> ApiResult<T> {
    serde_json::from_value(v).map_err(|_| ApiError::invalid(name.to_owned(), "invalid value."))
}

/// One line of plain text: trimmed, `max` characters, no control characters.
fn line(name: &str, v: Value, min: usize, max: usize) -> ApiResult<String> {
    let s: String = field(name, v)?;
    let s = s.trim().to_owned();
    let n = s.chars().count();
    if n < min || n > max || s.chars().any(char::is_control) {
        let what = if min > 0 {
            format!("{min}–{max} characters on one line.")
        } else {
            format!("at most {max} characters on one line.")
        };
        return Err(ApiError::invalid(name.to_owned(), what));
    }
    Ok(s)
}

/// Plain text that may span lines: at most `max` characters, no control characters other
/// than line breaks and tabs. Line endings are normalised to `\n`.
fn text(name: &str, v: Value, max: usize) -> ApiResult<String> {
    let s: String = field(name, v)?;
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let s = s.trim().to_owned();
    if s.chars().count() > max || s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(ApiError::invalid(
            name.to_owned(),
            format!("at most {max} characters of plain text."),
        ));
    }
    Ok(s)
}

fn unknown(name: String) -> ApiError {
    ApiError::bad_request(format!("Unknown setting {name}.")).with_field(name)
}

/// Applies a partial `SiteSettings` (as JSON) to `s`. Every error names the field. The
/// demo medium is only shape-checked here; [`check_demo_media`] does the rest.
pub fn apply_patch(s: &mut SiteSettings, patch: Map<String, Value>) -> ApiResult<()> {
    for (k, v) in patch {
        match k.as_str() {
            "siteName" => s.site_name = line(&k, v, 1, 40)?,
            "tagline" => s.tagline = line(&k, v, 0, 120)?,
            "heroTitle" => s.hero_title = line(&k, v, 0, 80)?,
            "heroText" => s.hero_text = text(&k, v, 300)?,
            "showGithub" => s.show_github = field(&k, v)?,
            "contact" => s.contact = line(&k, v, 0, 200)?,
            "signupOpen" => s.signup_open = field(&k, v)?,
            "manualPayments" => s.manual_payments = field(&k, v)?,
            "paymentInstructions" => s.payment_instructions = text(&k, v, 2000)?,
            "terms" => s.terms = text(&k, v, 50_000)?,
            "privacy" => s.privacy = text(&k, v, 50_000)?,
            "guestLinks" => s.guest_links = field(&k, v)?,
            "demo" => {
                let Value::Object(demo) = v else {
                    return Err(ApiError::invalid("demo", "invalid value."));
                };
                for (dk, dv) in demo {
                    let name = format!("demo.{dk}");
                    match dk.as_str() {
                        "enabled" => s.demo.enabled = field(&name, dv)?,
                        "seats" => {
                            let n: i64 = field(&name, dv)?;
                            let (lo, hi) = DEMO_SEATS;
                            if !(lo..=hi).contains(&n) {
                                return Err(ApiError::invalid(name, format!("{lo}–{hi}.")));
                            }
                            s.demo.seats = n;
                        }
                        "media" => s.demo.media = field(&name, dv)?,
                        _ => {
                            return Err(unknown(name));
                        }
                    }
                }
            }
            _ => return Err(unknown(k)),
        }
    }
    Ok(())
}

/// Validates a new demo medium and returns it in stored form: a link must classify as
/// YouTube, HLS or a direct media file (no network access); a file must be ready and
/// owned by an admin.
pub async fn check_demo_media(db: &SqlitePool, m: DemoMedia) -> ApiResult<DemoMedia> {
    match m {
        DemoMedia::Url { url } => {
            let c =
                resolve::classify(&url).map_err(|e| ApiError::invalid("demo.media.url", e.0))?;
            let playable = match c.media.source {
                MediaSource::Youtube | MediaSource::Hls => true,
                MediaSource::Direct => c.embeddable,
                MediaSource::File => false,
            };
            if !playable {
                return Err(ApiError::invalid(
                    "demo.media.url",
                    "use a YouTube link, an HLS playlist (.m3u8) or a link \
                     to a media file.",
                ));
            }
            Ok(DemoMedia::Url { url: c.media.url })
        }
        DemoMedia::File { file_id } => {
            let ok: Option<bool> = sqlx::query_scalar(
                "SELECT f.status = 'ready' AND u.role = 'admin'
                 FROM files f JOIN users u ON u.id = f.owner_id WHERE f.id = ?",
            )
            .bind(&file_id)
            .fetch_optional(db)
            .await?;
            if ok != Some(true) {
                return Err(ApiError::invalid(
                    "demo.media.fileId",
                    "choose a ready file from an admin's library.",
                ));
            }
            Ok(DemoMedia::File { file_id })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn patch(s: &mut SiteSettings, v: Value) -> ApiResult<()> {
        apply_patch(s, v.as_object().unwrap().clone())
    }

    #[test]
    fn stored_documents_fill_in_defaults() {
        let s: SiteSettings = serde_json::from_str(r#"{"siteName":"X"}"#).unwrap();
        assert_eq!(s.site_name, "X");
        assert!(s.signup_open && s.manual_payments && s.show_github);
        assert_eq!(s.demo.seats, 2);
    }

    #[test]
    fn patch_validation() {
        let mut s = SiteSettings::default();
        patch(
            &mut s,
            json!({ "siteName": "  Movie night ", "demo": { "seats": 4 }, "terms": "a\r\nb" }),
        )
        .unwrap();
        assert_eq!(s.site_name, "Movie night");
        assert_eq!(s.demo.seats, 4);
        assert!(!s.demo.enabled);
        assert_eq!(s.terms, "a\nb");
        for (bad, field) in [
            (json!({ "siteName": "" }), "siteName"),
            (json!({ "siteName": "x".repeat(41) }), "siteName"),
            (json!({ "tagline": "a\nb" }), "tagline"),
            (json!({ "signupOpen": "yes" }), "signupOpen"),
            (json!({ "demo": { "seats": 11 } }), "demo.seats"),
            (
                json!({ "demo": { "media": { "kind": "tape" } } }),
                "demo.media",
            ),
            (json!({ "colour": "red" }), "colour"),
            (json!({ "terms": "x".repeat(50_001) }), "terms"),
        ] {
            let e = patch(&mut s, bad.clone()).unwrap_err();
            assert!(e.message.contains(field), "{bad}: {}", e.message);
            assert_eq!(e.field.as_deref(), Some(field), "{bad}");
        }
    }
}
