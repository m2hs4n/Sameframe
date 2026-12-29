//! Stripe Checkout (PRODUCTION §7.4): creating a Checkout Session and verifying webhook
//! signatures. Written from Stripe's public documentation:
//! - <https://docs.stripe.com/api/checkout/sessions/create>
//! - <https://docs.stripe.com/webhooks#verify-manually>
//! - <https://docs.stripe.com/api/idempotent_requests>
//! - <https://docs.stripe.com/api/authentication>
//!
//! No Stripe SDK: one form-encoded `POST` and an HMAC check are all this needs.

use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The real API. Tests point `Config::stripe_api_base` at a local stand-in instead.
pub const API_BASE: &str = "https://api.stripe.com";
/// How far the signed timestamp may be from our clock (Stripe's libraries use 5 minutes).
pub const SIGNATURE_TOLERANCE_SECS: i64 = 5 * 60;
/// Webhook bodies larger than this are refused.
pub const WEBHOOK_BODY_MAX: usize = 512 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

// ------------------------------------------------------------------- signatures

/// HMAC-SHA256 (RFC 2104). Written out because the `hmac` crate in the tree (0.12) speaks
/// `digest` 0.10 while our `sha2` is 0.11; the unit tests check it against RFC 4231.
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut k = [0u8; BLOCK];
    if key.len() > BLOCK {
        let h: [u8; 32] = Sha256::digest(key).into();
        k[..32].copy_from_slice(&h);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let inner = Sha256::new()
        .chain_update(ipad)
        .chain_update(msg)
        .finalize();
    Sha256::new()
        .chain_update(opad)
        .chain_update(inner)
        .finalize()
        .into()
}

pub fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(DIGITS[(b >> 4) as usize] as char);
        s.push(DIGITS[(b & 15) as usize] as char);
    }
    s
}

fn from_hex_32(s: &str) -> Option<[u8; 32]> {
    let s = s.as_bytes();
    if s.len() != 64 {
        return None;
    }
    let nibble = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    };
    let mut out = [0u8; 32];
    for (i, pair) in s.chunks_exact(2).enumerate() {
        out[i] = (nibble(pair[0])? << 4) | nibble(pair[1])?;
    }
    Some(out)
}

/// Compares without an early exit, so the time taken does not tell how many bytes matched.
fn constant_time_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    std::hint::black_box(diff) == 0
}

/// The `v1` signature of `body` signed at `t` (what Stripe puts in `Stripe-Signature`).
pub fn sign(secret: &str, t: i64, body: &[u8]) -> String {
    to_hex(&signed_payload_mac(secret, t, body))
}

fn signed_payload_mac(secret: &str, t: i64, body: &[u8]) -> [u8; 32] {
    let mut payload = Vec::with_capacity(body.len() + 21);
    payload.extend_from_slice(t.to_string().as_bytes());
    payload.push(b'.');
    payload.extend_from_slice(body);
    hmac_sha256(secret.as_bytes(), &payload)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureError {
    /// No `t`, or no `v1`, or a `t` that is not a number.
    Malformed,
    /// No `v1` value matches.
    Mismatch,
    /// A valid signature, but the timestamp is outside the tolerance.
    Stale,
}

/// Verifies a `Stripe-Signature` header (`t=…,v1=…[,v1=…][,v0=…][,…]`) as Stripe documents
/// it: HMAC-SHA256 of `"{t}.{body}"` keyed with the endpoint secret, compared in constant
/// time with every `v1` entry; other entries (`v0`, debugging metadata) are ignored. A
/// match is then checked against `now_secs` with [`SIGNATURE_TOLERANCE_SECS`].
pub fn verify_signature(
    header: &str,
    body: &[u8],
    secret: &str,
    now_secs: i64,
) -> Result<(), SignatureError> {
    let mut t: Option<i64> = None;
    let mut sigs: Vec<&str> = Vec::new();
    for item in header.split(',') {
        let Some((k, v)) = item.trim().split_once('=') else {
            continue;
        };
        match k.trim() {
            "t" => t = Some(v.trim().parse().map_err(|_| SignatureError::Malformed)?),
            "v1" => sigs.push(v.trim()),
            _ => {}
        }
    }
    let Some(t) = t else {
        return Err(SignatureError::Malformed);
    };
    if sigs.is_empty() {
        return Err(SignatureError::Malformed);
    }
    let expected = signed_payload_mac(secret, t, body);
    let mut matched = false;
    for s in sigs {
        if let Some(given) = from_hex_32(s) {
            matched |= constant_time_eq(&expected, &given);
        }
    }
    if !matched {
        return Err(SignatureError::Mismatch);
    }
    if now_secs.abs_diff(t) > SIGNATURE_TOLERANCE_SECS as u64 {
        return Err(SignatureError::Stale);
    }
    Ok(())
}

// ------------------------------------------------------------------ Checkout Session

/// What one Checkout Session sells: one period of one plan.
#[derive(Debug, Clone)]
pub struct CheckoutRequest<'a> {
    pub order_id: &'a str,
    pub amount_minor: i64,
    /// ISO 4217; sent in lower case as Stripe asks.
    pub currency: &'a str,
    pub product_name: &'a str,
    pub customer_email: Option<&'a str>,
    pub success_url: &'a str,
    pub cancel_url: &'a str,
}

/// The parts of the Checkout Session we keep.
#[derive(Debug, Clone, Deserialize)]
pub struct CheckoutSession {
    pub id: String,
    pub url: String,
}

/// Why no session was created. Never shown to the buyer as is.
#[derive(Debug)]
pub enum CheckoutError {
    /// No answer (connection, TLS, timeout).
    Unreachable(String),
    /// Stripe answered with an error, or with something we could not read.
    Refused { status: u16, detail: String },
}

/// The `application/x-www-form-urlencoded` body of `POST /v1/checkout/sessions`.
pub fn checkout_form(req: &CheckoutRequest<'_>) -> String {
    let currency = req.currency.to_ascii_lowercase();
    let amount = req.amount_minor.to_string();
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("mode", "payment")
        .append_pair("line_items[0][price_data][currency]", &currency)
        .append_pair("line_items[0][price_data][unit_amount]", &amount)
        .append_pair(
            "line_items[0][price_data][product_data][name]",
            req.product_name,
        )
        .append_pair("line_items[0][quantity]", "1")
        .append_pair("client_reference_id", req.order_id)
        .append_pair("metadata[order_id]", req.order_id)
        .append_pair("success_url", req.success_url)
        .append_pair("cancel_url", req.cancel_url);
    if let Some(email) = req.customer_email {
        form.append_pair("customer_email", email);
    }
    form.finish()
}

/// The `Idempotency-Key` for an order's session: retrying the same order never makes a
/// second session (Stripe keeps keys for at least 24 hours).
pub fn idempotency_key(order_id: &str) -> String {
    format!("sameframe-checkout-{order_id}")
}

/// Creates a Checkout Session. `api_base` is [`API_BASE`] outside tests.
pub async fn create_checkout_session(
    http: &reqwest::Client,
    api_base: &str,
    secret_key: &str,
    req: &CheckoutRequest<'_>,
) -> Result<CheckoutSession, CheckoutError> {
    let url = format!("{}/v1/checkout/sessions", api_base.trim_end_matches('/'));
    let res = http
        .post(url)
        .bearer_auth(secret_key)
        .header("Idempotency-Key", idempotency_key(req.order_id))
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(checkout_form(req))
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|e| CheckoutError::Unreachable(e.without_url().to_string()))?;
    let status = res.status();
    let body = res
        .bytes()
        .await
        .map_err(|e| CheckoutError::Unreachable(e.without_url().to_string()))?;
    if !status.is_success() {
        return Err(CheckoutError::Refused {
            status: status.as_u16(),
            detail: error_detail(&body, secret_key),
        });
    }
    serde_json::from_slice::<CheckoutSession>(&body).map_err(|e| CheckoutError::Refused {
        status: status.as_u16(),
        detail: format!("unreadable session: {e}"),
    })
}

/// Stripe's error `type`, `code` and `message`, for the log. The secret key is scrubbed
/// in case a message ever echoes it.
fn error_detail(body: &[u8], secret_key: &str) -> String {
    #[derive(Deserialize)]
    struct Wrapper {
        error: Inner,
    }
    #[derive(Deserialize)]
    struct Inner {
        #[serde(rename = "type")]
        kind: Option<String>,
        code: Option<String>,
        message: Option<String>,
    }
    let text = match serde_json::from_slice::<Wrapper>(body) {
        Ok(w) => format!(
            "type={} code={} message={}",
            w.error.kind.as_deref().unwrap_or("-"),
            w.error.code.as_deref().unwrap_or("-"),
            w.error.message.as_deref().unwrap_or("-"),
        ),
        Err(_) => {
            let raw = String::from_utf8_lossy(body);
            let cut: String = raw.chars().take(300).collect();
            format!("unreadable error body: {cut}")
        }
    };
    if secret_key.is_empty() {
        text
    } else {
        text.replace(secret_key, "[redacted]")
    }
}

// ------------------------------------------------------------------------- events

/// A webhook event, reduced to what we read.
#[derive(Debug, Deserialize)]
pub struct Event {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub data: EventData,
}

#[derive(Debug, Deserialize)]
pub struct EventData {
    pub object: serde_json::Value,
}

/// The Checkout Session fields the webhook checks.
#[derive(Debug, Deserialize)]
pub struct SessionObject {
    pub id: String,
    pub client_reference_id: Option<String>,
    pub payment_status: Option<String>,
    pub amount_total: Option<i64>,
    pub currency: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231() {
        // Test case 1.
        assert_eq!(
            to_hex(&hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // Test case 2.
        assert_eq!(
            to_hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // Test case 6: a key longer than the block.
        assert_eq!(
            to_hex(&hmac_sha256(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn signature_vector_from_python() {
        // python3 -c "import hmac,hashlib; print(hmac.new(b'whsec_test',
        //   b'1700000000.{\"id\":\"evt_1\"}', hashlib.sha256).hexdigest())"
        assert_eq!(
            sign("whsec_test", 1_700_000_000, br#"{"id":"evt_1"}"#),
            PYTHON_VECTOR
        );
    }

    const PYTHON_VECTOR: &str = "c89214b5b5da833daed6f0b8c5bb6bd58cea9022bd80ccc78230f3942d632925";

    #[test]
    fn verify_accepts_and_rejects() {
        let body = br#"{"id":"evt_1","type":"checkout.session.completed"}"#;
        let t = 1_700_000_000;
        let good = sign("whsec_a", t, body);
        let ok = format!("t={t},v1={good}");
        assert_eq!(verify_signature(&ok, body, "whsec_a", t + 10), Ok(()));
        // Wrong secret.
        assert_eq!(
            verify_signature(&ok, body, "whsec_b", t),
            Err(SignatureError::Mismatch)
        );
        // Altered body.
        assert_eq!(
            verify_signature(&ok, b"{\"id\":\"evt_2\"}", "whsec_a", t),
            Err(SignatureError::Mismatch)
        );
        // Stale and future timestamps.
        assert_eq!(
            verify_signature(&ok, body, "whsec_a", t + 301),
            Err(SignatureError::Stale)
        );
        assert_eq!(
            verify_signature(&ok, body, "whsec_a", t - 301),
            Err(SignatureError::Stale)
        );
        assert_eq!(verify_signature(&ok, body, "whsec_a", t + 300), Ok(()));
        // Several v1 (a rolled secret), a v0 and debugging entries, in any order.
        let other = sign("whsec_old", t, body);
        let many = format!("secret=whsec_****,v0={good}, v1={other} ,t={t},v1={good},payload=abc");
        assert_eq!(verify_signature(&many, body, "whsec_a", t), Ok(()));
        // A matching v0 alone is not enough.
        assert_eq!(
            verify_signature(&format!("t={t},v0={good}"), body, "whsec_a", t),
            Err(SignatureError::Malformed)
        );
        // Malformed headers.
        for h in [
            "",
            "garbage",
            &format!("v1={good}"),
            &format!("t=abc,v1={good}"),
            &format!("t={t}"),
        ] {
            assert_eq!(
                verify_signature(h, body, "whsec_a", t),
                Err(SignatureError::Malformed),
                "{h:?}"
            );
        }
        // A v1 that is not hex, or the wrong length: no match.
        assert_eq!(
            verify_signature(
                &format!("t={t},v1=zz,v1={}", &good[..10]),
                body,
                "whsec_a",
                t
            ),
            Err(SignatureError::Mismatch)
        );
        // Upper-case hex is still the same signature.
        let upper = format!("t={t},v1={}", good.to_ascii_uppercase());
        assert_eq!(verify_signature(&upper, body, "whsec_a", t), Ok(()));
    }

    #[test]
    fn form_and_errors() {
        let form = checkout_form(&CheckoutRequest {
            order_id: "ord_1",
            amount_minor: 900,
            currency: "USD",
            product_name: "Sameframe — Pro & more",
            customer_email: Some("sam+x@example.com"),
            success_url: "https://w.example/billing?paid=ord_1",
            cancel_url: "https://w.example/billing?cancelled=ord_1",
        });
        let pairs: Vec<(String, String)> = url::form_urlencoded::parse(form.as_bytes())
            .into_owned()
            .collect();
        let get = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("mode"), Some("payment"));
        assert_eq!(get("line_items[0][price_data][currency]"), Some("usd"));
        assert_eq!(get("line_items[0][price_data][unit_amount]"), Some("900"));
        assert_eq!(
            get("line_items[0][price_data][product_data][name]"),
            Some("Sameframe — Pro & more")
        );
        assert_eq!(get("customer_email"), Some("sam+x@example.com"));
        assert_eq!(
            get("success_url"),
            Some("https://w.example/billing?paid=ord_1")
        );
        assert!(form.contains("sam%2Bx%40example.com"));

        let d = error_detail(
            br#"{"error":{"type":"invalid_request_error","message":"Invalid API Key provided: sk_test_123"}}"#,
            "sk_test_123",
        );
        assert!(d.contains("invalid_request_error"));
        assert!(!d.contains("sk_test_123"), "{d}");
    }
}
