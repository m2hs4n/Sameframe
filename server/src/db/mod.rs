//! SQLite pool and query modules, one per aggregate.

pub mod downloads;
pub mod files;
pub mod folders;
pub mod invites;
pub mod orders;
pub mod plans;
pub mod rooms;
pub mod sessions;
pub mod settings;
pub mod subscriptions;
pub mod subtitles;
pub mod uploads;
pub mod users;
pub mod vouchers;

use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use anyhow::Context;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

/// Opens (creating if needed) the database and runs the embedded migrations.
pub async fn connect(path: &Path) -> anyhow::Result<SqlitePool> {
    let opts = SqliteConnectOptions::from_str("sqlite://")?
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5))
        .pragma("temp_store", "memory")
        .statement_cache_capacity(256);
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .min_connections(1)
        .connect_with(opts)
        .await
        .with_context(|| format!("opening database {}", path.display()))?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("running database migrations")?;
    Ok(pool)
}

/// Whose library items a query may see (PRODUCTION §5.4, §9). Enforced inside the SQL of every
/// library query that takes one, never by filtering rows afterwards.
///
/// - Private mode: everything ([`Scope::ALL`], one shared library).
/// - Production mode, role `user`: their own items ([`Scope::own`]).
/// - Production mode, admins: their own items plus the shared ones (`owner_id NULL`) left from
///   a private-mode database ([`Scope::own_and_shared`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scope<'a> {
    owner: Option<&'a str>,
    shared: bool,
}

impl<'a> Scope<'a> {
    pub const ALL: Scope<'static> = Scope {
        owner: None,
        shared: true,
    };

    pub fn own(user_id: &'a str) -> Self {
        Self {
            owner: Some(user_id),
            shared: false,
        }
    }

    pub fn own_and_shared(user_id: &'a str) -> Self {
        Self {
            owner: Some(user_id),
            shared: true,
        }
    }

    /// `None` = no restriction.
    pub fn owner(&self) -> Option<&'a str> {
        self.owner
    }

    /// Items without an owner are included.
    pub fn shared(&self) -> bool {
        self.shared
    }

    /// Whether an item owned by `owner` is in this scope (for rows already loaded).
    pub fn contains(&self, owner: Option<&str>) -> bool {
        match (self.owner, owner) {
            (None, _) => true,
            (Some(me), Some(o)) => me == o,
            (Some(_), None) => self.shared,
        }
    }
}

/// The SQL condition of a [`Scope`] on `{alias}.owner_id`; bind it with [`bind_scope!`]
/// (three parameters, in place).
pub fn scope_sql(alias: &str) -> String {
    format!("(? IS NULL OR {alias}.owner_id = ? OR (? AND {alias}.owner_id IS NULL))")
}

/// Binds the three parameters of [`scope_sql`].
macro_rules! bind_scope {
    ($q:expr, $s:expr) => {{
        let s: $crate::db::Scope<'_> = $s;
        $q.bind(s.owner()).bind(s.owner()).bind(s.shared())
    }};
}
pub(crate) use bind_scope;
