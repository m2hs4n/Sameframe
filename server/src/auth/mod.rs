//! Accounts: password hashing, sessions, extractors, login rate limiting, validation.

pub mod bootstrap;
pub mod extract;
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

pub fn validate_password(p: &str) -> Result<(), ApiError> {
    if (8..=200).contains(&p.chars().count()) {
        Ok(())
    } else {
        Err(ApiError::bad_request("Passwords must be 8–200 characters."))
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
        assert!(validate_password("1234567").is_err());
        assert!(validate_password("12345678").is_ok());
        assert_eq!(validate_display_name("  Sam ").unwrap(), "Sam");
        assert!(validate_display_name("   ").is_err());
        assert_eq!(validate_color("#FFaa00").unwrap(), "#ffaa00");
        assert!(validate_color("ffaa00").is_err());
        assert!(validate_color("#ffaa0g").is_err());
    }
}
