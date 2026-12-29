//! Accounts: password hashing, sessions, extractors, login rate limiting, validation.

pub mod bootstrap;
pub mod extract;
pub mod guard;
pub mod password;
pub mod ratelimit;
pub mod session;

pub use extract::{AdminUser, AuthUser};

use crate::error::ApiError;

pub fn validate_username(u: &str) -> Result<(), ApiError> {
    let ok = (3..=32).contains(&u.len())
        && u.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    if ok {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "Usernames are 3–32 characters: letters, digits, '_', '.', '-'.",
        ))
    }
}

/// Longest e-mail address accepted (RFC 5321 path limit).
pub const EMAIL_MAX_LENGTH: usize = 254;

/// Trims and checks an e-mail address: `local@domain.tld`, no spaces or control
/// characters, at most 254 bytes. Deliberately loose; nothing is sent to it (yet).
pub fn validate_email(e: &str) -> Result<String, ApiError> {
    let e = e.trim();
    let ok = (3..=EMAIL_MAX_LENGTH).contains(&e.len())
        && !e.chars().any(|c| c.is_whitespace() || c.is_control())
        && e.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && !domain.contains('@')
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        });
    if ok {
        Ok(e.to_owned())
    } else {
        Err(ApiError::bad_request("That is not a valid e-mail address."))
    }
}

/// Longest password accepted, in characters.
pub const PASSWORD_MAX_LENGTH: usize = 200;

/// `min`–200 characters (`min` is `SAMEFRAME_PASSWORD_MIN_LENGTH`); never empty.
pub fn validate_password(p: &str, min: usize) -> Result<(), ApiError> {
    let min = min.max(1);
    if (min..=PASSWORD_MAX_LENGTH).contains(&p.chars().count()) {
        Ok(())
    } else if min == 1 {
        Err(ApiError::bad_request(format!(
            "Passwords must be 1–{PASSWORD_MAX_LENGTH} characters."
        )))
    } else {
        Err(ApiError::bad_request(format!(
            "Passwords must be at least {min} characters (at most {PASSWORD_MAX_LENGTH})."
        )))
    }
}

/// Trims and validates a display name (1–40 characters, no control characters).
pub fn validate_display_name(n: &str) -> Result<String, ApiError> {
    let n = n.trim();
    if (1..=40).contains(&n.chars().count()) && !n.chars().any(char::is_control) {
        Ok(n.to_owned())
    } else {
        Err(ApiError::bad_request(
            "Display names must be 1–40 characters.",
        ))
    }
}

/// `#rrggbb`, normalised to lowercase.
pub fn validate_color(c: &str) -> Result<String, ApiError> {
    let ok = c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if ok {
        Ok(c.to_ascii_lowercase())
    } else {
        Err(ApiError::bad_request("Colours must look like #rrggbb."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation() {
        assert!(validate_username("sam").is_ok());
        assert!(validate_username("a.b-c_9").is_ok());
        assert!(validate_username("ab").is_err());
        assert!(validate_username("has space").is_err());
        assert!(validate_username(&"x".repeat(33)).is_err());
        assert!(validate_password("1234", 1).is_ok());
        assert!(validate_password("a", 1).is_ok());
        assert!(validate_password("é", 1).is_ok());
        assert!(validate_password("", 1).is_err());
        assert!(validate_password("", 0).is_err());
        assert!(validate_password(&"x".repeat(200), 1).is_ok());
        assert!(validate_password(&"x".repeat(201), 1).is_err());
        let e = validate_password("123456789", 10).unwrap_err();
        assert!(e.message.contains("10"), "{}", e.message);
        assert!(validate_password("1234567890", 10).is_ok());
        // Characters, not bytes.
        assert!(validate_password(&"ä".repeat(10), 10).is_ok());
        assert!(validate_password(&"ä".repeat(9), 10).is_err());
        assert_eq!(validate_display_name("  Sam ").unwrap(), "Sam");
        assert!(validate_display_name("   ").is_err());
        assert_eq!(validate_email(" a@b.co ").unwrap(), "a@b.co");
        for bad in [
            "", "a", "a@b", "@b.co", "a@@b.co", "a b@c.co", "a@b.co.", "a@.co",
        ] {
            assert!(validate_email(bad).is_err(), "{bad}");
        }
        assert!(validate_email(&format!("{}@b.co", "x".repeat(260))).is_err());
        assert_eq!(validate_color("#FFaa00").unwrap(), "#ffaa00");
        assert!(validate_color("ffaa00").is_err());
        assert!(validate_color("#ffaa0g").is_err());
    }
}
