//! Login attempt limiter: 10 failed attempts per 5 minutes per (client IP, username).

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

pub const MAX_ATTEMPTS: usize = 10;
pub const WINDOW_MS: i64 = 5 * 60 * 1000;

#[derive(Default)]
pub struct LoginLimiter {
    attempts: Mutex<HashMap<String, VecDeque<i64>>>,
}

impl LoginLimiter {
    fn key(ip: &str, username: &str) -> String {
        format!("{ip}|{}", username.to_ascii_lowercase())
    }

    /// Whether another attempt is allowed right now.
    pub fn allowed(&self, ip: &str, username: &str, now: i64) -> bool {
        let mut map = self.attempts.lock().expect("limiter lock");
        match map.get_mut(&Self::key(ip, username)) {
            Some(q) => {
                while q.front().is_some_and(|t| *t <= now - WINDOW_MS) {
                    q.pop_front();
                }
                q.len() < MAX_ATTEMPTS
            }
            None => true,
        }
    }

    pub fn record_failure(&self, ip: &str, username: &str, now: i64) {
        let mut map = self.attempts.lock().expect("limiter lock");
        map.entry(Self::key(ip, username))
            .or_default()
            .push_back(now);
    }

    pub fn clear(&self, ip: &str, username: &str) {
        let mut map = self.attempts.lock().expect("limiter lock");
        map.remove(&Self::key(ip, username));
    }

    /// Drops keys whose attempts have all expired.
    pub fn prune(&self, now: i64) {
        let mut map = self.attempts.lock().expect("limiter lock");
        map.retain(|_, q| q.back().is_some_and(|t| *t > now - WINDOW_MS));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_and_expires() {
        let l = LoginLimiter::default();
        for i in 0..MAX_ATTEMPTS as i64 {
            assert!(l.allowed("1.2.3.4", "Sam", i));
            l.record_failure("1.2.3.4", "Sam", i);
        }
        assert!(!l.allowed("1.2.3.4", "sam", 100));
        assert!(l.allowed("1.2.3.5", "sam", 100));
        assert!(l.allowed("1.2.3.4", "other", 100));
        assert!(l.allowed("1.2.3.4", "sam", WINDOW_MS + 1));
        l.prune(WINDOW_MS * 3);
        assert!(l.attempts.lock().unwrap().is_empty());
    }
}
