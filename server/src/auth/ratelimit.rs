//! Login attempt limiter (PROTOCOL §2.2).
//!
//! Two windows of [`WINDOW_MS`]: [`MAX_ATTEMPTS`] failed attempts per (client IP, username),
//! and [`MAX_IP_ATTEMPTS`] failed attempts per client IP across all usernames, which slows
//! password spraying. There is deliberately no per-username lockout: it would let anyone
//! lock the admin out.
//!
//! Checking reserves a slot atomically, so a burst of concurrent requests cannot all pass
//! the check before any failure is recorded. The slot becomes the failure record unless
//! the attempt succeeds ([`Attempt::succeeded`]) or does not count ([`Attempt::release`]).
//! Both maps are bounded: expired entries are pruned as they are met, and at capacity the
//! least recently used key is evicted.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Mutex;

pub const MAX_ATTEMPTS: usize = 10;
pub const MAX_IP_ATTEMPTS: usize = 30;
pub const WINDOW_MS: i64 = 5 * 60 * 1000;
/// Most keys each map holds.
pub const MAX_KEYS: usize = 10_000;
/// Full sweeps of expired entries happen at most this often (plus when a map is full).
const PRUNE_EVERY_MS: i64 = 60 * 1000;

#[derive(Default)]
struct Windows {
    /// `ip|username` → attempt times.
    pairs: HashMap<String, VecDeque<i64>>,
    /// Client IP (IPv6: its /64) → attempt times.
    ips: HashMap<String, VecDeque<i64>>,
    last_prune: i64,
}

fn expire(q: &mut VecDeque<i64>, now: i64) {
    while q.front().is_some_and(|t| *t <= now - WINDOW_MS) {
        q.pop_front();
    }
}

fn prune_map(map: &mut HashMap<String, VecDeque<i64>>, now: i64) {
    map.retain(|_, q| {
        expire(q, now);
        !q.is_empty()
    });
}

/// Makes room for `key` in a full map: expired entries first, then the least recently used.
fn make_room(map: &mut HashMap<String, VecDeque<i64>>, key: &str, now: i64) {
    if map.len() < MAX_KEYS || map.contains_key(key) {
        return;
    }
    prune_map(map, now);
    if map.len() >= MAX_KEYS {
        let oldest = map
            .iter()
            .min_by_key(|(_, q)| q.back().copied().unwrap_or(i64::MIN))
            .map(|(k, _)| k.clone());
        if let Some(k) = oldest {
            map.remove(&k);
        }
    }
}

/// Removes one occurrence of `at` (a reservation) from `key`'s window.
fn unreserve(map: &mut HashMap<String, VecDeque<i64>>, key: &str, at: i64) {
    if let Some(q) = map.get_mut(key) {
        if let Some(i) = q.iter().rposition(|t| *t == at) {
            q.remove(i);
        }
        if q.is_empty() {
            map.remove(key);
        }
    }
}

/// The per-IP key: the address itself, or its /64 for IPv6 (one subscriber's block).
/// Unparseable values (e.g. a forwarded header) are cut to a bounded length.
fn ip_key(ip: &str) -> String {
    match ip.parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) if v6.to_ipv4_mapped().is_none() => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
        Ok(IpAddr::V6(v6)) => v6.to_ipv4_mapped().expect("checked").to_string(),
        Ok(IpAddr::V4(v4)) => v4.to_string(),
        Err(_) => ip.chars().take(64).collect(),
    }
}

#[derive(Default)]
pub struct LoginLimiter {
    windows: Mutex<Windows>,
}

/// A reserved login attempt. Dropping it without calling a method counts it as a failure.
#[must_use]
pub struct Attempt<'a> {
    limiter: &'a LoginLimiter,
    pair: String,
    ip: String,
    at: i64,
}

impl Attempt<'_> {
    /// The attempt failed: its slot stays as the failure record.
    pub fn failed(self) {}

    /// Correct credentials: clears the (IP, username) window. The per-IP window only loses
    /// this attempt's own slot, so one valid account cannot reset a spraying counter.
    pub fn succeeded(self) {
        let mut w = self.limiter.lock();
        w.pairs.remove(&self.pair);
        unreserve(&mut w.ips, &self.ip, self.at);
    }

    /// The attempt does not count either way (e.g. a disabled account).
    pub fn release(self) {
        let mut w = self.limiter.lock();
        unreserve(&mut w.pairs, &self.pair, self.at);
        unreserve(&mut w.ips, &self.ip, self.at);
    }
}

impl LoginLimiter {
    fn lock(&self) -> std::sync::MutexGuard<'_, Windows> {
        self.windows.lock().expect("limiter lock")
    }

    /// Reserves an attempt for `(ip, username)`; `None` when a limit is reached.
    /// `username` must already be validated (bounded length).
    pub fn reserve(&self, ip: &str, username: &str, now: i64) -> Option<Attempt<'_>> {
        let ip = ip_key(ip);
        let pair = format!("{ip}|{}", username.to_ascii_lowercase());
        let mut guard = self.lock();
        let w = &mut *guard;
        if now - w.last_prune >= PRUNE_EVERY_MS {
            prune_map(&mut w.pairs, now);
            prune_map(&mut w.ips, now);
            w.last_prune = now;
        }
        let full = |map: &mut HashMap<String, VecDeque<i64>>, key: &str, max: usize| {
            map.get_mut(key).is_some_and(|q| {
                expire(q, now);
                q.len() >= max
            })
        };
        if full(&mut w.pairs, &pair, MAX_ATTEMPTS) || full(&mut w.ips, &ip, MAX_IP_ATTEMPTS) {
            return None;
        }
        make_room(&mut w.pairs, &pair, now);
        make_room(&mut w.ips, &ip, now);
        w.pairs.entry(pair.clone()).or_default().push_back(now);
        w.ips.entry(ip.clone()).or_default().push_back(now);
        drop(guard);
        Some(Attempt {
            limiter: self,
            pair,
            ip,
            at: now,
        })
    }

    /// Drops keys whose attempts have all expired.
    pub fn prune(&self, now: i64) {
        let mut w = self.lock();
        prune_map(&mut w.pairs, now);
        prune_map(&mut w.ips, now);
        w.last_prune = now;
    }

    #[cfg(test)]
    fn sizes(&self) -> (usize, usize) {
        let w = self.lock();
        (w.pairs.len(), w.ips.len())
    }
}

/// A plain sliding-window counter per key: at most `max` hits per `window_ms`. Used for
/// sign-ups (per IP) and voucher redemption (per user) (PRODUCTION §3.1, §7.3).
pub struct WindowLimiter {
    max: usize,
    window_ms: i64,
    keys: Mutex<HashMap<String, VecDeque<i64>>>,
}

impl WindowLimiter {
    pub fn new(max: usize, window_ms: i64) -> Self {
        Self {
            max,
            window_ms,
            keys: Mutex::default(),
        }
    }

    /// Records a hit for `key`; `false` (nothing recorded) when the limit is reached.
    pub fn hit(&self, key: &str, now: i64) -> bool {
        let mut map = self.keys.lock().expect("limiter lock");
        let window = self.window_ms;
        let trim = |q: &mut VecDeque<i64>| {
            while q.front().is_some_and(|t| *t <= now - window) {
                q.pop_front();
            }
        };
        if let Some(q) = map.get_mut(key) {
            trim(q);
            if q.len() >= self.max {
                return false;
            }
        }
        if map.len() >= MAX_KEYS && !map.contains_key(key) {
            map.retain(|_, q| {
                trim(q);
                !q.is_empty()
            });
            if map.len() >= MAX_KEYS {
                let oldest = map
                    .iter()
                    .min_by_key(|(_, q)| q.back().copied().unwrap_or(i64::MIN))
                    .map(|(k, _)| k.clone());
                if let Some(k) = oldest {
                    map.remove(&k);
                }
            }
        }
        map.entry(key.to_owned()).or_default().push_back(now);
        true
    }

    /// [`hit`](Self::hit) keyed by client IP (IPv6: its /64).
    pub fn hit_ip(&self, ip: &str, now: i64) -> bool {
        self.hit(&ip_key(ip), now)
    }

    /// Whether `key` is below the limit, without recording anything. Used where only
    /// failures count (wrong passwords): check first, [`hit`](Self::hit) on failure.
    pub fn allows(&self, key: &str, now: i64) -> bool {
        let map = self.keys.lock().expect("limiter lock");
        map.get(key)
            .is_none_or(|q| q.iter().filter(|t| **t > now - self.window_ms).count() < self.max)
    }

    /// Drops keys whose hits have all expired.
    pub fn prune(&self, now: i64) {
        let window = self.window_ms;
        self.keys.lock().expect("limiter lock").retain(|_, q| {
            while q.front().is_some_and(|t| *t <= now - window) {
                q.pop_front();
            }
            !q.is_empty()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_limiter() {
        let l = WindowLimiter::new(2, 100);
        assert!(l.hit("a", 0));
        assert!(l.hit("a", 10));
        assert!(!l.hit("a", 20));
        assert!(l.hit("b", 20));
        assert!(l.hit("a", 101));
        assert!(l.hit_ip("2001:db8:1:2::1", 0));
        assert!(l.hit_ip("2001:db8:1:2::2", 0));
        assert!(!l.hit_ip("2001:db8:1:2::3", 0));
        assert!(!l.allows("a", 100));
        assert!(l.allows("a", 120));
        assert!(l.allows("c", 0));
        l.prune(1000);
        assert!(l.keys.lock().unwrap().is_empty());
    }

    #[test]
    fn limits_and_expires() {
        let l = LoginLimiter::default();
        for i in 0..MAX_ATTEMPTS as i64 {
            l.reserve("1.2.3.4", "Sam", i).unwrap().failed();
        }
        assert!(l.reserve("1.2.3.4", "sam", 100).is_none());
        l.reserve("1.2.3.5", "sam", 100).unwrap().release();
        l.reserve("1.2.3.4", "other", 100).unwrap().release();
        l.reserve("1.2.3.4", "sam", WINDOW_MS + 1)
            .unwrap()
            .release();
        l.prune(WINDOW_MS * 3);
        assert_eq!(l.sizes(), (0, 0));
    }

    #[test]
    fn reservations_are_atomic() {
        let l = LoginLimiter::default();
        // Ten reservations in flight, none settled yet: the eleventh is refused.
        let held: Vec<_> = (0..MAX_ATTEMPTS)
            .map(|_| l.reserve("1.2.3.4", "sam", 5).unwrap())
            .collect();
        assert!(l.reserve("1.2.3.4", "sam", 5).is_none());
        // A success clears the pair's window but keeps the other failures per IP.
        let mut held = held.into_iter();
        held.next().unwrap().succeeded();
        for a in held {
            a.failed();
        }
        assert!(l.reserve("1.2.3.4", "sam", 6).is_some());
        let w = l.lock();
        assert_eq!(w.ips["1.2.3.4"].len(), MAX_ATTEMPTS - 1 + 1);
    }

    #[test]
    fn release_and_success_free_the_slot() {
        let l = LoginLimiter::default();
        for _ in 0..MAX_ATTEMPTS * 2 {
            l.reserve("1.2.3.4", "sam", 1).unwrap().release();
        }
        for _ in 0..MAX_ATTEMPTS * 2 {
            l.reserve("1.2.3.4", "sam", 1).unwrap().succeeded();
        }
        assert_eq!(l.sizes(), (0, 0));
    }

    #[test]
    fn per_ip_limit_across_usernames() {
        let l = LoginLimiter::default();
        for i in 0..MAX_IP_ATTEMPTS {
            l.reserve("1.2.3.4", &format!("user{i}"), 10)
                .unwrap()
                .failed();
        }
        assert!(l.reserve("1.2.3.4", "fresh", 10).is_none());
        // Another client is unaffected: the username itself is never locked.
        l.reserve("5.6.7.8", "user0", 10).unwrap().succeeded();
        // IPv6 clients are counted per /64.
        for i in 0..MAX_IP_ATTEMPTS {
            l.reserve(&format!("2001:db8:1:2::{:x}", i + 1), &format!("x{i}"), 10)
                .unwrap()
                .failed();
        }
        assert!(l.reserve("2001:db8:1:2:ffff::1", "y", 10).is_none());
        assert!(l.reserve("2001:db8:1:3::1", "y", 10).is_some());
        assert!(l.reserve("1.2.3.4", "fresh", 10 + WINDOW_MS).is_some());
    }

    #[test]
    fn maps_are_bounded() {
        let l = LoginLimiter::default();
        for i in 0..MAX_KEYS + 50 {
            let ip = format!("10.{}.{}.{}", i >> 16, (i >> 8) & 255, i & 255);
            l.reserve(&ip, "sam", i as i64).unwrap().failed();
        }
        let (pairs, ips) = l.sizes();
        assert!(pairs <= MAX_KEYS && ips <= MAX_KEYS, "{pairs} {ips}");
        // The most recent keys survive eviction.
        let w = l.lock();
        assert!(w.ips.contains_key("10.0.39.65"));
        assert!(!w.ips.contains_key("10.0.0.0"));
        drop(w);
        // Expired entries are swept opportunistically, not only by the janitor.
        l.reserve("1.1.1.1", "sam", 10 * WINDOW_MS)
            .unwrap()
            .failed();
        assert_eq!(l.sizes(), (1, 1));
        // Garbage forwarded "addresses" are bounded.
        assert_eq!(ip_key(&"x".repeat(5000)).len(), 64);
    }
}
