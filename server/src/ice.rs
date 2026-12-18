//! WebRTC ICE servers handed to call participants (ARCHITECTURE §15, PROTOCOL §5.3).
//!
//! `SAMEFRAME_ICE_SERVERS` is passed through as configured. With `SAMEFRAME_TURN_URLS` and
//! `SAMEFRAME_TURN_SECRET` an extra TURN entry carries short-lived credentials in the
//! coturn `use-auth-secret` ("TURN REST API") scheme: `username = "<unix expiry>:<userId>"`,
//! `credential = base64(HMAC-SHA1(secret, username))`.

use std::fmt;

use anyhow::{Context, bail};
use base64::Engine;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha1::Sha1;

/// How long handed-out TURN credentials stay valid.
pub const TURN_TTL_SECS: i64 = 12 * 3600;

/// The public STUN server used when `SAMEFRAME_ICE_SERVERS` is unset.
pub const DEFAULT_STUN: &str = "stun:stun.l.google.com:19302";

/// `IceServer.urls`: one URL or several.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IceUrls {
    One(String),
    Many(Vec<String>),
}

impl IceUrls {
    fn iter(&self) -> impl Iterator<Item = &String> {
        match self {
            IceUrls::One(u) => std::slice::from_ref(u).iter(),
            IceUrls::Many(v) => v.iter(),
        }
    }
}

/// `IceServer` (PROTOCOL §1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IceServer {
    pub urls: IceUrls,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

/// TURN relay with a shared secret. `Debug` never shows the secret.
#[derive(Clone)]
pub struct Turn {
    pub urls: Vec<String>,
    pub secret: String,
}

impl fmt::Debug for Turn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Turn")
            .field("urls", &self.urls)
            .field("secret", &"<redacted>")
            .finish()
    }
}

/// Everything needed to build a participant's ICE server list.
#[derive(Debug, Clone)]
pub struct IceConfig {
    pub servers: Vec<IceServer>,
    pub turn: Option<Turn>,
}

impl Default for IceConfig {
    fn default() -> Self {
        Self {
            servers: vec![IceServer {
                urls: IceUrls::One(DEFAULT_STUN.into()),
                username: None,
                credential: None,
            }],
            turn: None,
        }
    }
}

impl IceConfig {
    /// Parses `SAMEFRAME_ICE_SERVERS`, `SAMEFRAME_TURN_URLS` and `SAMEFRAME_TURN_SECRET`
    /// (already trimmed; `None` when unset or empty).
    pub fn from_env(
        servers: Option<&str>,
        turn_urls: Option<&str>,
        turn_secret: Option<&str>,
    ) -> anyhow::Result<Self> {
        let servers = match servers {
            None => Self::default().servers,
            Some(raw) => {
                let list: Vec<IceServer> = serde_json::from_str(raw).context(
                    "SAMEFRAME_ICE_SERVERS must be a JSON array of \
                     {\"urls\": string | string[], \"username\"?: string, \"credential\"?: string}",
                )?;
                for (i, s) in list.iter().enumerate() {
                    let mut urls = s.urls.iter().peekable();
                    if urls.peek().is_none() {
                        bail!("SAMEFRAME_ICE_SERVERS: an entry has no urls");
                    }
                    for u in urls {
                        if !["stun:", "stuns:", "turn:", "turns:"]
                            .iter()
                            .any(|p| u.starts_with(p))
                        {
                            bail!(
                                "SAMEFRAME_ICE_SERVERS: {u:?} is not a stun:, stuns:, turn: or turns: URL"
                            );
                        }
                    }
                    // Browsers refuse the whole list (and so every call) over such an entry.
                    let is_turn = s
                        .urls
                        .iter()
                        .any(|u| u.starts_with("turn:") || u.starts_with("turns:"));
                    let missing = |v: &Option<String>| v.as_deref().is_none_or(str::is_empty);
                    if is_turn && (missing(&s.username) || missing(&s.credential)) {
                        let urls: Vec<&String> = s.urls.iter().collect();
                        bail!(
                            "SAMEFRAME_ICE_SERVERS: entry {} (urls {urls:?}) has a turn: or turns: \
                             URL and needs a non-empty \"username\" and \"credential\"",
                            i + 1
                        );
                    }
                }
                list
            }
        };
        let turn = match (turn_urls, turn_secret) {
            (None, None) => None,
            (Some(urls), Some(secret)) => {
                let urls: Vec<String> = urls
                    .split(',')
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                    .map(str::to_owned)
                    .collect();
                if urls.is_empty() {
                    bail!("SAMEFRAME_TURN_URLS must list at least one turn: or turns: URL");
                }
                if let Some(bad) = urls
                    .iter()
                    .find(|u| !u.starts_with("turn:") && !u.starts_with("turns:"))
                {
                    bail!("SAMEFRAME_TURN_URLS: {bad:?} is not a turn: or turns: URL");
                }
                Some(Turn {
                    urls,
                    secret: secret.to_owned(),
                })
            }
            (Some(_), None) => bail!("SAMEFRAME_TURN_URLS is set but SAMEFRAME_TURN_SECRET is not"),
            (None, Some(_)) => bail!("SAMEFRAME_TURN_SECRET is set but SAMEFRAME_TURN_URLS is not"),
        };
        Ok(Self { servers, turn })
    }

    /// The list for one participant, with fresh TURN credentials. `now_ms` is epoch ms.
    pub fn servers_for(&self, user_id: &str, now_ms: i64) -> Vec<IceServer> {
        let mut list = self.servers.clone();
        if let Some(turn) = &self.turn {
            let expiry = now_ms.div_euclid(1000) + TURN_TTL_SECS;
            let (username, credential) = turn_credential(&turn.secret, user_id, expiry);
            list.push(IceServer {
                urls: IceUrls::Many(turn.urls.clone()),
                username: Some(username),
                credential: Some(credential),
            });
        }
        list
    }
}

/// `(username, credential)` for the coturn `use-auth-secret` scheme.
pub fn turn_credential(secret: &str, user_id: &str, expiry_secs: i64) -> (String, String) {
    let username = format!("{expiry_secs}:{user_id}");
    let mut mac = Hmac::<Sha1>::new_from_slice(secret.as_bytes()).expect("HMAC takes any key");
    mac.update(username.as_bytes());
    let credential = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
    (username, credential)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_credential_matches_known_vector() {
        // python3 -c "import hmac,hashlib,base64; print(base64.b64encode(hmac.new(
        //     b'north-secret', b'1700043200:user1', hashlib.sha1).digest()).decode())"
        // (HMAC bytes cb8ee969bb30781335625417ef4c1af338058450, also checked with openssl)
        let (u, c) = turn_credential("north-secret", "user1", 1_700_043_200);
        assert_eq!(u, "1700043200:user1");
        assert_eq!(c, "y47pabsweBM1YlQX70wa8zgFhFA=");
    }

    #[test]
    fn defaults_and_parsing() {
        let c = IceConfig::from_env(None, None, None).unwrap();
        assert_eq!(
            serde_json::to_value(c.servers_for("u", 0)).unwrap(),
            serde_json::json!([{ "urls": "stun:stun.l.google.com:19302" }])
        );
        let c = IceConfig::from_env(Some("[]"), None, None).unwrap();
        assert!(c.servers_for("u", 0).is_empty());
        let c = IceConfig::from_env(
            Some(r#"[{"urls":["stun:a:3478","turn:b:3478"],"username":"x","credential":"y"}]"#),
            None,
            None,
        )
        .unwrap();
        assert_eq!(c.servers[0].username.as_deref(), Some("x"));

        for bad in [
            "nope",
            "{}",
            r#"[{"url":"stun:a"}]"#,
            r#"[{"urls":[]}]"#,
            r#"[{"urls":"http://a"}]"#,
        ] {
            let e = IceConfig::from_env(Some(bad), None, None).unwrap_err();
            assert!(format!("{e:#}").contains("SAMEFRAME_ICE_SERVERS"), "{e:#}");
        }
        assert!(IceConfig::from_env(None, Some("turn:a"), None).is_err());

        // TURN entries need credentials; STUN entries do not.
        for bad in [
            r#"[{"urls":"turn:t:3478"}]"#,
            r#"[{"urls":"turns:t:5349","username":"x"}]"#,
            r#"[{"urls":["stun:a:3478","turn:t:3478"],"credential":"y"}]"#,
            r#"[{"urls":"stun:a"},{"urls":"turn:t:3478","username":"","credential":"y"}]"#,
            r#"[{"urls":"turn:t:3478","username":"x","credential":""}]"#,
        ] {
            let e = format!(
                "{:#}",
                IceConfig::from_env(Some(bad), None, None).unwrap_err()
            );
            assert!(e.contains("SAMEFRAME_ICE_SERVERS: entry "), "{e}");
            assert!(
                e.contains("\"turn:t:3478\"") || e.contains("\"turns:t:5349\""),
                "{e}"
            );
            assert!(e.contains("username") && e.contains("credential"), "{e}");
        }
        let e = IceConfig::from_env(
            Some(r#"[{"urls":"stun:a"},{"urls":"turn:t:3478"}]"#),
            None,
            None,
        )
        .unwrap_err();
        assert!(format!("{e:#}").contains("entry 2 "), "{e:#}");
        let c = IceConfig::from_env(Some(r#"[{"urls":["stun:a","stuns:b"]}]"#), None, None);
        assert!(c.unwrap().servers[0].username.is_none());
        assert!(IceConfig::from_env(None, None, Some("s")).is_err());
        assert!(IceConfig::from_env(None, Some("stun:a"), Some("s")).is_err());
    }

    #[test]
    fn turn_entry_is_fresh_and_redacted() {
        let c = IceConfig::from_env(
            Some("[]"),
            Some("turn:t.example:3478, turns:t.example:5349"),
            Some("s3cret"),
        )
        .unwrap();
        assert!(!format!("{c:?}").contains("s3cret"));
        let list = c.servers_for("alice", 1_000_000_500);
        assert_eq!(list.len(), 1);
        let t = &list[0];
        assert_eq!(
            t.urls,
            IceUrls::Many(vec![
                "turn:t.example:3478".into(),
                "turns:t.example:5349".into()
            ])
        );
        let expiry = 1_000_000 + TURN_TTL_SECS;
        assert_eq!(t.username.as_deref(), Some(&*format!("{expiry}:alice")));
        assert_eq!(
            t.credential.as_deref(),
            Some(&*turn_credential("s3cret", "alice", expiry).1)
        );
    }
}
