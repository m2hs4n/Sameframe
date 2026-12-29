//! `vouchers` and `voucher_uses` (PRODUCTION §7.3).

use serde::Serialize;
use sqlx::{FromRow, SqliteConnection, SqliteExecutor, SqlitePool};

/// Code characters: no `I`, `L`, `O`, `0`, `1` (easy to confuse when typed).
pub const ALPHABET: &[u8; 31] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
pub const CODE_LEN: usize = 16;

#[derive(Debug, Clone, FromRow)]
pub struct VoucherRow {
    /// 16 characters, no dashes.
    pub code: String,
    pub plan_id: Option<String>,
    pub plan_name: String,
    pub period_days: Option<i64>,
    pub max_uses: i64,
    pub uses: i64,
    pub expires_at: Option<i64>,
    pub note: Option<String>,
    pub created_by: Option<String>,
    pub created_at: i64,
}

/// The `Voucher` wire type.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Voucher {
    /// `XXXX-XXXX-XXXX-XXXX`.
    pub code: String,
    pub plan_id: Option<String>,
    pub plan_name: String,
    pub period_days: Option<i64>,
    pub max_uses: i64,
    pub uses: i64,
    pub expires_at: Option<i64>,
    pub note: Option<String>,
    pub created_at: i64,
}

impl VoucherRow {
    pub fn to_api(&self) -> Voucher {
        Voucher {
            code: format_code(&self.code),
            plan_id: self.plan_id.clone(),
            plan_name: self.plan_name.clone(),
            period_days: self.period_days,
            max_uses: self.max_uses,
            uses: self.uses,
            expires_at: self.expires_at,
            note: self.note.clone(),
            created_at: self.created_at,
        }
    }
}

/// A new random code (16 characters, uniformly drawn from [`ALPHABET`]).
pub fn new_code() -> String {
    let mut out = String::with_capacity(CODE_LEN);
    while out.len() < CODE_LEN {
        let mut buf = [0u8; 32];
        crate::util::random_bytes(&mut buf);
        // 248 = 8 × 31: rejecting the rest keeps every character equally likely.
        for b in buf {
            if out.len() < CODE_LEN && b < 248 {
                out.push(ALPHABET[(b % 31) as usize] as char);
            }
        }
    }
    out
}

/// `ABCDEFGHJKMNPQRS` → `ABCD-EFGH-JKMN-PQRS`.
pub fn format_code(code: &str) -> String {
    code.as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

/// Typed input → stored form: dashes and spaces dropped, upper case. `None` if it cannot
/// be a code.
pub fn normalize_code(input: &str) -> Option<String> {
    let code: String = input
        .chars()
        .filter(|c| !matches!(c, '-' | ' ' | '\t'))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (code.len() == CODE_LEN && code.bytes().all(|b| ALPHABET.contains(&b))).then_some(code)
}

pub async fn insert(tx: &mut SqliteConnection, v: &VoucherRow) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO vouchers (code, plan_id, plan_name, period_days, max_uses, uses,
             expires_at, note, created_by, created_at)
         VALUES (?, ?, ?, ?, ?, 0, ?, ?, ?, ?)",
    )
    .bind(&v.code)
    .bind(&v.plan_id)
    .bind(&v.plan_name)
    .bind(v.period_days)
    .bind(v.max_uses)
    .bind(v.expires_at)
    .bind(&v.note)
    .bind(&v.created_by)
    .bind(v.created_at)
    .execute(&mut *tx)
    .await
    .map(|_| ())
}

/// Newest first.
pub async fn list(db: &SqlitePool) -> sqlx::Result<Vec<VoucherRow>> {
    sqlx::query_as("SELECT * FROM vouchers ORDER BY created_at DESC, code")
        .fetch_all(db)
        .await
}

pub async fn get(db: impl SqliteExecutor<'_>, code: &str) -> sqlx::Result<Option<VoucherRow>> {
    sqlx::query_as("SELECT * FROM vouchers WHERE code = ?")
        .bind(code)
        .fetch_optional(db)
        .await
}

pub async fn delete(db: &SqlitePool, code: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("DELETE FROM vouchers WHERE code = ?")
        .bind(code)
        .execute(db)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// Uses the code once for `user_id`: it must exist, have a plan, not be used up or
/// expired, and not have been redeemed by this user before. `false` otherwise.
pub async fn consume(
    tx: &mut SqliteConnection,
    code: &str,
    user_id: &str,
    now: i64,
) -> sqlx::Result<bool> {
    let r = sqlx::query(
        "UPDATE vouchers SET uses = uses + 1
         WHERE code = ?1 AND plan_id IS NOT NULL AND uses < max_uses
           AND (expires_at IS NULL OR expires_at > ?2)
           AND NOT EXISTS (SELECT 1 FROM voucher_uses WHERE code = ?1 AND user_id = ?3)",
    )
    .bind(code)
    .bind(now)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query("INSERT INTO voucher_uses (code, user_id, used_at) VALUES (?, ?, ?)")
        .bind(code)
        .bind(user_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        let c = new_code();
        assert_eq!(c.len(), CODE_LEN);
        assert!(c.bytes().all(|b| ALPHABET.contains(&b)));
        let shown = format_code(&c);
        assert_eq!(shown.len(), 19);
        assert_eq!(normalize_code(&shown).as_deref(), Some(c.as_str()));
        assert_eq!(
            normalize_code(&shown.to_ascii_lowercase()).as_deref(),
            Some(c.as_str())
        );
        assert_eq!(
            normalize_code("abcd efgh-jkmn-pqrs").as_deref(),
            Some("ABCDEFGHJKMNPQRS")
        );
        assert_eq!(normalize_code("ABCD-EFGH-JKMN-PQR"), None);
        // `O` and `0` are not in the alphabet.
        assert_eq!(normalize_code("OOOO-0000-AAAA-BBBB"), None);
    }
}
