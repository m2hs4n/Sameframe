//! What a user may do (PRODUCTION §3.2, §4.2). This module is the single place that answers it:
//! every capability check and every `User` / `Account` response goes through an
//! [`Entitlement`].
//!
//! - Private mode and admins: unlimited (`limits: None`); capability flags come from the
//!   stored columns (admins have all), exactly as before the production edition.
//! - Production mode, role `user`: the limits of the active subscription, or [`Limits::NONE`]
//!   without one; the capability flags are derived from those limits and the stored
//!   columns are ignored.
//!
//! Expiry is evaluated when the entitlement is built (`expiresAt` against now); nothing
//! flips a flag in the background.

use std::collections::HashMap;

use sqlx::SqlitePool;

use crate::config::Mode;
use crate::db;
use crate::db::rooms::RoomRow;
use crate::db::subscriptions::SubscriptionRow;
use crate::db::users::{Caps, User, UserRow};
use crate::downloads::worker::Downloads;
use crate::state::AppState;

pub use crate::db::subscriptions::{Limits, Subscription};

const NO_CAPS: Caps = Caps {
    create_rooms: false,
    upload: false,
    download: false,
    manage_library: false,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Entitlement {
    /// What applies now; `None` = unlimited (private mode, admins).
    pub limits: Option<Limits>,
    /// The user's last subscription, also when expired; `None` in private mode and for
    /// users who never had one.
    pub subscription: Option<Subscription>,
    /// The capability flags are derived from `limits` (production mode, role `user`).
    derived: bool,
    guest: bool,
}

impl Entitlement {
    /// No limits, stored capability flags (private mode).
    pub fn unlimited() -> Self {
        Self {
            limits: None,
            subscription: None,
            derived: false,
            guest: false,
        }
    }

    /// Builds the entitlement from the user and their subscription row as of `now`.
    pub fn resolve(mode: Mode, user: &UserRow, sub: Option<&SubscriptionRow>, now: i64) -> Self {
        let guest = user.is_guest();
        if !mode.is_production() {
            return Self {
                guest,
                ..Self::unlimited()
            };
        }
        let subscription = sub.map(|s| s.to_api(now));
        if user.is_admin() {
            return Self {
                limits: None,
                subscription,
                derived: false,
                guest,
            };
        }
        let limits = match sub {
            Some(s) if s.is_active(now) => s.limits(),
            _ => Limits::NONE,
        };
        Self {
            limits: Some(limits),
            subscription,
            derived: true,
            guest,
        }
    }

    /// The plan decides what this user may do (production mode, role `user`): a refusal is
    /// `402 plan_required` rather than `403 forbidden` (PRODUCTION §5.3).
    pub fn plan_decides(&self) -> bool {
        self.derived && !self.guest
    }

    /// `402 plan_required` when the plan decides, else `403 forbidden` (private mode).
    pub fn refusal(&self, plan: &str, forbidden: &str) -> crate::error::ApiError {
        if self.plan_decides() {
            crate::error::ApiError::plan_required(plan)
        } else {
            crate::error::ApiError::forbidden(forbidden)
        }
    }

    /// No limits at all (private mode, admins).
    pub fn is_unlimited(&self) -> bool {
        self.limits.is_none()
    }

    /// The last subscription exists and has not expired.
    pub fn has_active_plan(&self) -> bool {
        self.subscription.as_ref().is_some_and(|s| s.active)
    }

    /// Unlimited, or on an active plan. A user's rooms in production mode are suspended without one
    /// (§4.3).
    pub fn in_good_standing(&self) -> bool {
        self.is_unlimited() || self.has_active_plan()
    }

    /// The effective capability flags (`User.can*`).
    pub fn caps(&self, user: &UserRow) -> Caps {
        if self.guest {
            return NO_CAPS;
        }
        match (&self.limits, self.derived) {
            (Some(l), true) => {
                let active = self.has_active_plan();
                let storage = l.storage_bytes > 0;
                Caps {
                    create_rooms: active && l.max_rooms > 0,
                    upload: active && storage,
                    download: active && storage && l.downloads,
                    manage_library: false,
                }
            }
            _ => user.caps(),
        }
    }

    /// Bytes the user may store; `None` = unlimited.
    pub fn storage_limit(&self) -> Option<i64> {
        self.limits.map(|l| l.storage_bytes)
    }

    /// Bytes still free given `used`; `None` = unlimited. Never negative.
    pub fn storage_left(&self, used: i64) -> Option<i64> {
        self.storage_limit().map(|l| (l - used).max(0))
    }

    /// Rooms the user may own; `None` = unlimited.
    pub fn max_rooms(&self) -> Option<i64> {
        self.limits.map(|l| l.max_rooms)
    }

    /// Seats in the user's rooms, the owner included; `None` = unlimited.
    pub fn max_viewers(&self) -> Option<i64> {
        self.limits.map(|l| l.max_viewers)
    }

    /// Calls may be used in the user's rooms.
    pub fn calls_allowed(&self) -> bool {
        self.limits.is_none_or(|l| l.calls)
    }

    /// The user's rooms may have a public (guest) link. In private mode the site setting
    /// `guestLinks` decides in addition (part 2).
    pub fn public_links_allowed(&self) -> bool {
        self.limits.is_none_or(|l| l.public_links)
    }

    /// The `User` wire shape with the effective flags, as others (admins) see it.
    pub fn user_api(&self, user: &UserRow) -> User {
        user.to_api(self.caps(user))
    }

    /// The user's own `User` shape (with `guestRoomId`).
    pub fn own_user_api(&self, user: &UserRow) -> User {
        user.to_own_api(self.caps(user))
    }
}

/// What a room's owner's plan gives the room now (PRODUCTION §4.3, §5.2, §5.3, §6). Read when
/// somebody joins and for room responses, never cached for the room's lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoomTerms {
    /// Seats, the owner included; `None` = unlimited.
    pub capacity: Option<i64>,
    /// The owner has no active plan: nobody but admins may enter.
    pub suspended: bool,
    /// Calls are available.
    pub calls: bool,
    /// The owner's plan allows a public link (production; private mode: the site setting
    /// decides and is not read here). Never for demo rooms.
    pub public_links: bool,
}

impl RoomTerms {
    /// Private mode and admin-owned rooms.
    pub const UNLIMITED: RoomTerms = RoomTerms {
        capacity: None,
        suspended: false,
        calls: true,
        public_links: true,
    };

    /// The terms of a room whose owner has `owner`; `demo_seats` is set for a demo room
    /// (the site's `demo.seats`): those are never suspended and have no calls.
    pub fn of(owner: &Entitlement, demo_seats: Option<i64>) -> Self {
        match demo_seats {
            Some(seats) => Self {
                capacity: Some(seats),
                suspended: false,
                calls: false,
                public_links: false,
            },
            None => Self {
                capacity: owner.max_viewers(),
                suspended: !owner.in_good_standing(),
                calls: owner.calls_allowed(),
                public_links: owner.in_good_standing() && owner.public_links_allowed(),
            },
        }
    }
}

/// The current [`RoomTerms`] of `room` (two queries in production mode, none in private mode).
pub async fn room_terms(state: &AppState, room: &RoomRow) -> sqlx::Result<RoomTerms> {
    Ok(room_terms_many(state, std::slice::from_ref(room))
        .await?
        .remove(&room.id)
        .unwrap_or(RoomTerms::UNLIMITED))
}

/// [`room_terms`] of many rooms, by room id; one entitlement lookup per distinct owner.
pub async fn room_terms_many(
    state: &AppState,
    rooms: &[RoomRow],
) -> sqlx::Result<HashMap<String, RoomTerms>> {
    let mode = state.config.mode;
    if !mode.is_production() {
        return Ok(rooms
            .iter()
            .map(|r| (r.id.clone(), RoomTerms::UNLIMITED))
            .collect());
    }
    let demo_seats = if rooms.iter().any(|r| r.demo) {
        Some(crate::site::load(&state.db).await?.demo.seats)
    } else {
        None
    };
    let mut owners: HashMap<&str, Option<Entitlement>> = HashMap::new();
    for r in rooms {
        if !owners.contains_key(r.owner_id.as_str()) {
            let ent = of_user_id(&state.db, mode, &r.owner_id)
                .await?
                .map(|(_, e)| e);
            owners.insert(&r.owner_id, ent);
        }
    }
    Ok(rooms
        .iter()
        .map(|r| {
            let terms = match owners.get(r.owner_id.as_str()) {
                Some(Some(ent)) => RoomTerms::of(ent, demo_seats.filter(|_| r.demo)),
                _ => RoomTerms::UNLIMITED,
            };
            (r.id.clone(), terms)
        })
        .collect())
}

/// The entitlement of `user` now (one query in production mode, none in private mode).
pub async fn of(db: &SqlitePool, mode: Mode, user: &UserRow) -> sqlx::Result<Entitlement> {
    if !mode.is_production() {
        return Ok(Entitlement::resolve(mode, user, None, 0));
    }
    let sub = db::subscriptions::get(db, &user.id).await?;
    Ok(Entitlement::resolve(
        mode,
        user,
        sub.as_ref(),
        crate::util::now_ms(),
    ))
}

/// The entitlement of the user `user_id` (e.g. a room's owner), with the user row.
pub async fn of_user_id(
    db: &SqlitePool,
    mode: Mode,
    user_id: &str,
) -> sqlx::Result<Option<(UserRow, Entitlement)>> {
    let Some(user) = db::users::get(db, user_id).await? else {
        return Ok(None);
    };
    let ent = of(db, mode, &user).await?;
    Ok(Some((user, ent)))
}

/// Entitlements of many users by id, with one query.
pub async fn of_many(
    db: &SqlitePool,
    mode: Mode,
    users: &[UserRow],
) -> sqlx::Result<HashMap<String, Entitlement>> {
    let subs = if mode.is_production() {
        db::subscriptions::all(db).await?
    } else {
        HashMap::new()
    };
    let now = crate::util::now_ms();
    Ok(users
        .iter()
        .map(|u| {
            let e = Entitlement::resolve(mode, u, subs.get(&u.id), now);
            (u.id.clone(), e)
        })
        .collect())
}

/// The own `User` wire shape of `user` with their effective flags (with `guestRoomId`).
pub async fn own_user_api(db: &SqlitePool, mode: Mode, user: &UserRow) -> sqlx::Result<User> {
    Ok(of(db, mode, user).await?.own_user_api(user))
}

/// Storage a user uses (PRODUCTION §5.1): their library files, the declared size of their open
/// uploads and the bytes on disk of their running downloads (from the worker's memory).
pub async fn storage_used(
    db: &SqlitePool,
    downloads: &Downloads,
    user_id: &str,
) -> sqlx::Result<i64> {
    let stored: i64 = sqlx::query_scalar(
        "SELECT (SELECT COALESCE(SUM(size), 0) FROM files WHERE owner_id = ?1)
              + (SELECT COALESCE(SUM(size), 0) FROM uploads WHERE user_id = ?1)",
    )
    .bind(user_id)
    .fetch_one(db)
    .await?;
    Ok(stored + downloads.bytes_of(user_id))
}

/// [`storage_used`] of every user that uses any, by user id (one query).
pub async fn storage_used_by_all(
    db: &SqlitePool,
    downloads: &Downloads,
) -> sqlx::Result<HashMap<String, i64>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT owner, SUM(bytes) FROM (
             SELECT owner_id AS owner, size AS bytes FROM files WHERE owner_id IS NOT NULL
             UNION ALL
             SELECT user_id, size FROM uploads)
         GROUP BY owner",
    )
    .fetch_all(db)
    .await?;
    let mut used: HashMap<String, i64> = rows.into_iter().collect();
    for (user, bytes) in downloads.bytes_by_user() {
        *used.entry(user).or_default() += bytes;
    }
    Ok(used)
}

/// Rooms the user owns that count towards `maxRooms` (demo rooms do not).
pub async fn rooms_owned(db: &SqlitePool, user_id: &str) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM rooms WHERE owner_id = ? AND demo = 0")
        .bind(user_id)
        .fetch_one(db)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(role: &str) -> UserRow {
        UserRow {
            id: "u".into(),
            username: "u".into(),
            display_name: "U".into(),
            password_hash: String::new(),
            role: role.into(),
            can_create_rooms: true,
            can_upload: true,
            can_download: true,
            can_manage_library: true,
            disabled: false,
            avatar_color: "#ffffff".into(),
            created_at: 0,
            last_seen_at: None,
            email: None,
            guest_room_id: None,
        }
    }

    fn sub(expires_at: Option<i64>, storage: i64, downloads: bool) -> SubscriptionRow {
        SubscriptionRow {
            user_id: "u".into(),
            plan_id: Some("p".into()),
            plan_name: "P".into(),
            storage_bytes: storage,
            max_viewers: 3,
            max_rooms: 2,
            downloads,
            calls: true,
            public_links: false,
            started_at: 0,
            expires_at,
        }
    }

    #[test]
    fn private_mode_uses_stored_flags() {
        let mut u = user("user");
        u.can_upload = false;
        let e = Entitlement::resolve(Mode::Private, &u, Some(&sub(None, 0, false)), 10);
        assert!(e.is_unlimited() && e.subscription.is_none());
        let c = e.caps(&u);
        assert!(c.create_rooms && !c.upload && c.download && c.manage_library);
    }

    #[test]
    fn production_flags_are_derived() {
        let u = user("user");
        let none = Entitlement::resolve(Mode::Production, &u, None, 10);
        assert_eq!(none.limits, Some(Limits::NONE));
        assert_eq!(none.caps(&u), NO_CAPS);
        assert!(!none.in_good_standing());

        let active = Entitlement::resolve(Mode::Production, &u, Some(&sub(Some(11), 5, true)), 10);
        assert!(active.has_active_plan());
        let c = active.caps(&u);
        assert!(c.create_rooms && c.upload && c.download && !c.manage_library);
        assert_eq!(active.storage_left(2), Some(3));
        assert_eq!(active.storage_left(9), Some(0));
        assert_eq!(active.max_rooms(), Some(2));

        let streaming = Entitlement::resolve(Mode::Production, &u, Some(&sub(None, 0, true)), 10);
        let c = streaming.caps(&u);
        assert!(c.create_rooms && !c.upload && !c.download);

        // Expired: the subscription is still reported, the limits are gone.
        let expired = Entitlement::resolve(Mode::Production, &u, Some(&sub(Some(10), 5, true)), 10);
        assert!(!expired.has_active_plan());
        assert!(expired.subscription.is_some());
        assert_eq!(expired.limits, Some(Limits::NONE));
        assert_eq!(expired.caps(&u), NO_CAPS);

        let admin = user("admin");
        let e = Entitlement::resolve(Mode::Production, &admin, None, 10);
        assert!(e.is_unlimited());
        assert!(e.caps(&admin).manage_library);
    }
}
