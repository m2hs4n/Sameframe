//! First-run admin account.

use anyhow::Context;
use sqlx::SqlitePool;

use super::{password, validate_password, validate_username};
use crate::config::Config;
use crate::db;
use crate::db::users::{Caps, NewUser};
use crate::util;

/// Creates the first admin if no admin exists. With no `SAMEFRAME_ADMIN_PASSWORD` a random
/// password is generated and logged once.
pub async fn ensure_admin(db: &SqlitePool, config: &Config) -> anyhow::Result<()> {
    if db::users::admin_exists(db).await? {
        return Ok(());
    }
    let username = config.admin_username.as_str();
    validate_username(username)
        .map_err(|e| anyhow::anyhow!("SAMEFRAME_ADMIN_USERNAME: {}", e.message))?;
    let (pw, generated) = match &config.admin_password {
        Some(p) => {
            validate_password(p, config.password_min_length)
                .map_err(|e| anyhow::anyhow!("SAMEFRAME_ADMIN_PASSWORD: {}", e.message))?;
            (p.clone(), false)
        }
        None => (util::random_id(20), true),
    };
    if db::users::by_username(db, username).await?.is_some() {
        anyhow::bail!(
            "no admin account exists but the user {username:?} does; \
             set SAMEFRAME_ADMIN_USERNAME to a free username"
        );
    }
    let hash = password::hash(pw.clone()).await?;
    let all = Caps {
        create_rooms: true,
        upload: true,
        download: true,
        manage_library: true,
    };
    db::users::insert(
        db,
        &util::new_id(),
        &NewUser {
            username,
            display_name: username,
            password_hash: &hash,
            role: "admin",
            caps: all,
            avatar_color: "#ffb224",
            email: None,
        },
        util::now_ms(),
    )
    .await
    .context("creating the first admin")?;

    if generated {
        tracing::warn!(
            "\n\n  ┌─────────────────────────────────────────────────────────────┐\n  \
             │ Created the first admin account.                            │\n  \
             │   username: {username:<48}│\n  \
             │   password: {pw:<48}│\n  \
             │ Sign in and change this password. It is shown only once.    │\n  \
             └─────────────────────────────────────────────────────────────┘\n"
        );
    } else {
        tracing::info!(%username, "created the first admin account");
    }
    Ok(())
}
