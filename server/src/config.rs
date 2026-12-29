//! Configuration from `SAMEFRAME_*` environment variables (ARCHITECTURE §13).

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, bail};

use crate::ice::IceConfig;

/// `SAMEFRAME_CALL_MAX` bounds: a mesh call needs two people and grows quadratically.
pub const CALL_MAX_RANGE: (u64, u64) = (2, 16);

/// `SAMEFRAME_PASSWORD_MIN_LENGTH` bounds (characters). The maximum password length is fixed.
pub const PASSWORD_MIN_RANGE: (u64, u64) = (1, 64);

/// The edition this build is: a constant of the branch, not a setting (`GET /meta`, `GET /site`).
pub const EDITION: &str = "production";
/// The edition's name in logs.
pub const PRODUCT_NAME: &str = "Sameframe Production";

/// `SAMEFRAME_MODE` (PRODUCTION §2): read once at start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Invite-only server.
    Private,
    /// Open sign-up, plans, quotas (PRODUCTION.md); the default.
    #[default]
    Production,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Private => "private",
            Mode::Production => "production",
        }
    }

    pub fn is_production(self) -> bool {
        self == Mode::Production
    }
}

impl serde::Serialize for Mode {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

/// Password minimum in production mode when `SAMEFRAME_PASSWORD_MIN_LENGTH` is unset.
pub const PRODUCTION_PASSWORD_MIN: usize = 8;

#[derive(Debug, Clone)]
pub struct Config {
    /// `SAMEFRAME_MODE`: `production` (default) or `private`.
    pub mode: Mode,
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    pub static_dir: PathBuf,
    /// Origin of `SAMEFRAME_PUBLIC_URL` (`scheme://host[:port]`, no trailing slash).
    pub public_origin: Option<String>,
    pub admin_username: String,
    pub admin_password: Option<String>,
    /// `SAMEFRAME_PASSWORD_MIN_LENGTH`: shortest password accepted, in characters (1–64,
    /// default 8 in production mode, 1 in private mode: any non-empty password).
    pub password_min_length: usize,
    pub session_days: i64,
    pub max_upload_mb: u64,
    pub max_download_mb: u64,
    /// `SAMEFRAME_MIN_FREE_MB`: free space uploads and downloads must leave on the data
    /// disk. Unset: 1 GiB or 1 % of the disk, whichever is smaller.
    pub min_free_mb: Option<u64>,
    pub download_concurrency: usize,
    pub process_concurrency: usize,
    pub allow_private_downloads: bool,
    pub trust_proxy: bool,
    pub log: String,
    /// External tools (`SAMEFRAME_FFMPEG_BIN`, `SAMEFRAME_FFPROBE_BIN`, `SAMEFRAME_YTDLP_BIN`):
    /// a name looked up on `PATH` or a path.
    pub ffmpeg_bin: String,
    pub ffprobe_bin: String,
    pub ytdlp_bin: String,
    /// `SAMEFRAME_CALL_MAX`: people in one room's voice/video call (2–16, default 8).
    pub call_max: usize,
    /// `SAMEFRAME_ICE_SERVERS`, `SAMEFRAME_TURN_URLS`, `SAMEFRAME_TURN_SECRET`.
    pub ice: IceConfig,
    /// `SAMEFRAME_STRIPE_SECRET_KEY` and `SAMEFRAME_STRIPE_WEBHOOK_SECRET` (PRODUCTION §7.4);
    /// Stripe Checkout is available only when both are set.
    pub stripe_secret_key: Option<String>,
    pub stripe_webhook_secret: Option<String>,
    /// Where Stripe's API is: always [`crate::stripe::API_BASE`]. Not read from the
    /// environment; tests set it to a local stand-in.
    pub stripe_api_base: String,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Builds the config from any key lookup (used by tests).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let var = |k: &str| {
            get(k)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        let parse_num = |k: &str, default: u64| -> anyhow::Result<u64> {
            match var(k) {
                Some(v) => v.parse().with_context(|| format!("{k} must be a number")),
                None => Ok(default),
            }
        };
        let parse_bool = |k: &str| -> anyhow::Result<bool> {
            match var(k).as_deref().map(str::to_ascii_lowercase).as_deref() {
                None | Some("false" | "0" | "no" | "off") => Ok(false),
                Some("true" | "1" | "yes" | "on") => Ok(true),
                Some(v) => bail!("{k} must be true or false, got {v:?}"),
            }
        };

        let mode = match var("SAMEFRAME_MODE")
            .map(|m| m.to_ascii_lowercase())
            .as_deref()
        {
            None => Mode::default(),
            Some("production") => Mode::Production,
            Some("private") => Mode::Private,
            Some(_) => bail!(
                "SAMEFRAME_MODE must be production or private, got {:?}",
                var("SAMEFRAME_MODE").unwrap_or_default()
            ),
        };
        let bind = var("SAMEFRAME_BIND")
            .unwrap_or_else(|| "0.0.0.0:8080".into())
            .parse()
            .context("SAMEFRAME_BIND must be host:port")?;
        let public_origin = match var("SAMEFRAME_PUBLIC_URL") {
            Some(u) => Some(parse_origin(&u)?),
            None => None,
        };
        let (pw_lo, pw_hi) = PASSWORD_MIN_RANGE;
        let password_min_length = match var("SAMEFRAME_PASSWORD_MIN_LENGTH") {
            None if mode.is_production() => PRODUCTION_PASSWORD_MIN as u64,
            None => pw_lo,
            Some(v) => match v.parse::<u64>() {
                Ok(n) if (pw_lo..=pw_hi).contains(&n) => n,
                _ => bail!(
                    "SAMEFRAME_PASSWORD_MIN_LENGTH must be a number from {pw_lo} to {pw_hi}, got {v:?}"
                ),
            },
        } as usize;
        let session_days = parse_num("SAMEFRAME_SESSION_DAYS", 30)?.clamp(1, 3650) as i64;
        let (call_min, call_max) = CALL_MAX_RANGE;
        let call_max = parse_num("SAMEFRAME_CALL_MAX", 8)?.clamp(call_min, call_max) as usize;
        let ice = IceConfig::from_env(
            var("SAMEFRAME_ICE_SERVERS").as_deref(),
            var("SAMEFRAME_TURN_URLS").as_deref(),
            get("SAMEFRAME_TURN_SECRET")
                .filter(|s| !s.is_empty())
                .as_deref(),
        )?;

        let secret = |k: &str| {
            get(k)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        Ok(Self {
            mode,
            bind,
            data_dir: var("SAMEFRAME_DATA_DIR")
                .unwrap_or_else(|| "./data".into())
                .into(),
            static_dir: var("SAMEFRAME_STATIC_DIR")
                .unwrap_or_else(|| "./public".into())
                .into(),
            public_origin,
            admin_username: var("SAMEFRAME_ADMIN_USERNAME").unwrap_or_else(|| "admin".into()),
            admin_password: get("SAMEFRAME_ADMIN_PASSWORD").filter(|p| !p.is_empty()),
            password_min_length,
            session_days,
            max_upload_mb: parse_num("SAMEFRAME_MAX_UPLOAD_MB", 20480)?,
            max_download_mb: parse_num("SAMEFRAME_MAX_DOWNLOAD_MB", 20480)?,
            min_free_mb: match var("SAMEFRAME_MIN_FREE_MB") {
                Some(_) => Some(parse_num("SAMEFRAME_MIN_FREE_MB", 0)?),
                None => None,
            },
            download_concurrency: parse_num("SAMEFRAME_DOWNLOAD_CONCURRENCY", 2)?.max(1) as usize,
            process_concurrency: parse_num("SAMEFRAME_PROCESS_CONCURRENCY", 1)?.max(1) as usize,
            allow_private_downloads: parse_bool("SAMEFRAME_ALLOW_PRIVATE_DOWNLOADS")?,
            trust_proxy: parse_bool("SAMEFRAME_TRUST_PROXY")?,
            log: var("SAMEFRAME_LOG").unwrap_or_else(|| "info".into()),
            ffmpeg_bin: var("SAMEFRAME_FFMPEG_BIN").unwrap_or_else(|| "ffmpeg".into()),
            ffprobe_bin: var("SAMEFRAME_FFPROBE_BIN").unwrap_or_else(|| "ffprobe".into()),
            ytdlp_bin: var("SAMEFRAME_YTDLP_BIN").unwrap_or_else(|| "yt-dlp".into()),
            call_max,
            ice,
            stripe_secret_key: secret("SAMEFRAME_STRIPE_SECRET_KEY"),
            stripe_webhook_secret: secret("SAMEFRAME_STRIPE_WEBHOOK_SECRET"),
            stripe_api_base: crate::stripe::API_BASE.to_owned(),
        })
    }

    /// Both Stripe variables are set (whether or not Stripe can be used).
    pub fn stripe_configured(&self) -> bool {
        self.stripe_secret_key.is_some() && self.stripe_webhook_secret.is_some()
    }

    /// Stripe Checkout is active (PRODUCTION §7.4): both Stripe variables and
    /// `SAMEFRAME_PUBLIC_URL` are set (Checkout needs absolute return addresses).
    pub fn stripe_enabled(&self) -> bool {
        self.stripe_configured() && self.public_origin.is_some()
    }

    /// Whether cookies must carry `Secure`.
    pub fn secure_cookies(&self) -> bool {
        self.public_origin
            .as_deref()
            .is_some_and(|o| o.starts_with("https://"))
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("sameframe.db")
    }

    /// Library blobs (`media/ab/<id>.<ext>`).
    pub fn media_dir(&self) -> PathBuf {
        self.data_dir.join("media")
    }

    /// Thumbnails (`thumbs/ab/<id>.webp`).
    pub fn thumbs_dir(&self) -> PathBuf {
        self.data_dir.join("thumbs")
    }

    /// Uploads and downloads in progress, intermediate processing outputs.
    pub fn tmp_dir(&self) -> PathBuf {
        self.data_dir.join("tmp")
    }

    pub fn max_upload_bytes(&self) -> u64 {
        self.max_upload_mb.saturating_mul(1024 * 1024)
    }

    /// Bytes that must stay free on a disk of `total` bytes (see `min_free_mb`).
    pub fn min_free_bytes(&self, total: u64) -> u64 {
        match self.min_free_mb {
            Some(mb) => mb.saturating_mul(1024 * 1024),
            None => (total / 100).min(1024 * 1024 * 1024),
        }
    }
}

/// Normalises a URL to its origin, e.g. `https://Watch.example.com/x` → `https://watch.example.com`.
fn parse_origin(raw: &str) -> anyhow::Result<String> {
    let url = url::Url::parse(raw).context("SAMEFRAME_PUBLIC_URL must be an absolute URL")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        bail!("SAMEFRAME_PUBLIC_URL must be an http(s) URL");
    }
    Ok(url.origin().ascii_serialization())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> anyhow::Result<Config> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|k| map.get(k).cloned())
    }

    #[test]
    fn defaults() {
        let c = cfg(&[]).unwrap();
        assert_eq!(c.bind.to_string(), "0.0.0.0:8080");
        assert_eq!(c.data_dir, PathBuf::from("./data"));
        assert_eq!(c.session_days, 30);
        assert!(!c.secure_cookies());
        assert!(!c.trust_proxy);
        assert_eq!(c.ytdlp_bin, "yt-dlp");
        assert_eq!(c.ffprobe_bin, "ffprobe");
        assert_eq!(c.max_upload_bytes(), 20480 * 1024 * 1024);
        assert_eq!(c.min_free_mb, None);
        // 1 % of the disk, at most 1 GiB.
        assert_eq!(c.min_free_bytes(50 * 1024 * 1024 * 1024), 512 * 1024 * 1024);
        assert_eq!(
            c.min_free_bytes(500 * 1024 * 1024 * 1024),
            1024 * 1024 * 1024
        );
        let c = cfg(&[("SAMEFRAME_MIN_FREE_MB", "5")]).unwrap();
        assert_eq!(c.min_free_bytes(u64::MAX), 5 * 1024 * 1024);
        assert!(cfg(&[("SAMEFRAME_MIN_FREE_MB", "lots")]).is_err());
    }

    #[test]
    fn call_settings() {
        let c = cfg(&[]).unwrap();
        assert_eq!(c.call_max, 8);
        assert_eq!(c.ice.servers.len(), 1);
        assert!(c.ice.turn.is_none());
        assert_eq!(cfg(&[("SAMEFRAME_CALL_MAX", "1")]).unwrap().call_max, 2);
        assert_eq!(cfg(&[("SAMEFRAME_CALL_MAX", "99")]).unwrap().call_max, 16);
        assert_eq!(cfg(&[("SAMEFRAME_CALL_MAX", "4")]).unwrap().call_max, 4);
        assert!(cfg(&[("SAMEFRAME_CALL_MAX", "many")]).is_err());
        assert!(
            cfg(&[("SAMEFRAME_ICE_SERVERS", "[]")])
                .unwrap()
                .ice
                .servers
                .is_empty()
        );
        let e = cfg(&[("SAMEFRAME_ICE_SERVERS", "stun:x")]).unwrap_err();
        assert!(format!("{e:#}").contains("SAMEFRAME_ICE_SERVERS must be a JSON array"));
        let c = cfg(&[
            ("SAMEFRAME_TURN_URLS", "turn:t.example:3478"),
            ("SAMEFRAME_TURN_SECRET", "s"),
        ])
        .unwrap();
        assert_eq!(c.ice.turn.unwrap().urls, ["turn:t.example:3478"]);
        assert!(cfg(&[("SAMEFRAME_TURN_URLS", "turn:t.example:3478")]).is_err());
        // A static TURN entry without credentials would break every call: refuse to start.
        let e = cfg(&[(
            "SAMEFRAME_ICE_SERVERS",
            r#"[{"urls":"stun:s.example"},{"urls":["turn:t.example:3478"]}]"#,
        )])
        .unwrap_err();
        let e = format!("{e:#}");
        assert!(e.contains("entry 2"), "{e}");
        assert!(e.contains("turn:t.example:3478"), "{e}");
        assert!(e.contains("username") && e.contains("credential"), "{e}");
        let c = cfg(&[(
            "SAMEFRAME_ICE_SERVERS",
            r#"[{"urls":"turn:t.example:3478","username":"u","credential":"p"}]"#,
        )])
        .unwrap();
        assert_eq!(c.ice.servers[0].credential.as_deref(), Some("p"));
    }

    #[test]
    fn password_min_length() {
        assert_eq!(cfg(&[]).unwrap().password_min_length, 8);
        let c = cfg(&[("SAMEFRAME_MODE", "private")]).unwrap();
        assert_eq!(c.password_min_length, 1);
        let c = cfg(&[("SAMEFRAME_PASSWORD_MIN_LENGTH", " 10 ")]).unwrap();
        assert_eq!(c.password_min_length, 10);
        assert_eq!(
            cfg(&[("SAMEFRAME_PASSWORD_MIN_LENGTH", "64")])
                .unwrap()
                .password_min_length,
            64
        );
        for bad in ["0", "65", "-1", "eight", "1.5"] {
            let e = cfg(&[("SAMEFRAME_PASSWORD_MIN_LENGTH", bad)]).unwrap_err();
            assert!(
                format!("{e:#}").contains("SAMEFRAME_PASSWORD_MIN_LENGTH"),
                "{bad}: {e:#}"
            );
        }
    }

    #[test]
    fn mode() {
        let c = cfg(&[]).unwrap();
        assert_eq!(c.mode, Mode::Production);
        assert!(!c.stripe_enabled());
        assert_eq!(
            cfg(&[("SAMEFRAME_MODE", " Production ")]).unwrap().mode,
            Mode::Production
        );
        assert_eq!(
            cfg(&[("SAMEFRAME_MODE", "private")]).unwrap().mode,
            Mode::Private
        );
        for bad in ["public", "saas"] {
            let e = cfg(&[("SAMEFRAME_MODE", bad)]).unwrap_err();
            assert!(format!("{e:#}").contains("SAMEFRAME_MODE"), "{bad}: {e:#}");
        }
        // Production mode raises the default password minimum; an explicit value still wins.
        let c = cfg(&[("SAMEFRAME_MODE", "production")]).unwrap();
        assert_eq!(c.password_min_length, 8);
        let c = cfg(&[
            ("SAMEFRAME_MODE", "production"),
            ("SAMEFRAME_PASSWORD_MIN_LENGTH", "3"),
        ])
        .unwrap();
        assert_eq!(c.password_min_length, 3);
        let c = cfg(&[("SAMEFRAME_STRIPE_SECRET_KEY", "sk")]).unwrap();
        assert!(!c.stripe_enabled());
        let c = cfg(&[
            ("SAMEFRAME_STRIPE_SECRET_KEY", "sk"),
            ("SAMEFRAME_STRIPE_WEBHOOK_SECRET", "wh"),
        ])
        .unwrap();
        // Without a public address Stripe stays off (no return URLs).
        assert!(c.stripe_configured());
        assert!(!c.stripe_enabled());
        let c = cfg(&[
            ("SAMEFRAME_STRIPE_SECRET_KEY", "sk"),
            ("SAMEFRAME_STRIPE_WEBHOOK_SECRET", "wh"),
            ("SAMEFRAME_PUBLIC_URL", "https://watch.example.com"),
        ])
        .unwrap();
        assert!(c.stripe_enabled());
    }

    #[test]
    fn public_url_normalised() {
        let c = cfg(&[(
            "SAMEFRAME_PUBLIC_URL",
            "https://Watch.Example.com/some/path",
        )])
        .unwrap();
        assert_eq!(
            c.public_origin.as_deref(),
            Some("https://watch.example.com")
        );
        assert!(c.secure_cookies());
        assert!(cfg(&[("SAMEFRAME_PUBLIC_URL", "ftp://x")]).is_err());
        assert!(cfg(&[("SAMEFRAME_TRUST_PROXY", "maybe")]).is_err());
    }
}
