//! Account deletion with a seven-day frozen hold before anonymization.
use super::*;
use crate::auth;
use serde_json::Value;

const PHRASE: &str = "я согласен с удалением моего аккаунта";
const HOLD_SECS: i64 = 7 * 24 * 60 * 60;

fn normalized(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

pub async fn status(pool: &SqlitePool, t: &[u8]) -> Result<Value> {
    let raw: String = sqlx::query_scalar(include_str!("../queries/account_deletion_status.sql"))
        .bind(t).fetch_optional(pool).await?.ok_or(Error::Unauthorized)?;
    serde_json::from_str(&raw).map_err(|_| Error::Invalid)
}

/// Freeze the account for a week. Requires the exact consent phrase, the
/// current password and, when enabled, a valid MFA code.
pub async fn request(pool: &SqlitePool, t: &[u8], key: Option<&[u8; 32]>, password: String, confirmation: &str, proof: Option<&str>) -> Result<Value> {
    if normalized(confirmation) != PHRASE { return Err(Error::ConfirmationMismatch); }
    let u = auth::user_for_token(pool, t).await?;
    auth::rate(pool, &format!("delete:{u}"), 5).await?;
    let hash = crate::reauth::prepare(pool,t,&u,"delete",password).await?;
    let mut tx = writer(pool).await?;
    if crate::personal::actor(&mut tx, t).await? != u { return Err(Error::Unauthorized); }
    crate::reauth::consume(&mut tx,t,&u,"delete",&hash).await?;
    auth::consume(&mut tx, &u, key, proof).await?;
    sqlx::query("UPDATE users SET deletion_requested_at=unixepoch(),deletion_due_at=unixepoch()+? WHERE id=? AND deleted_at IS NULL")
        .bind(HOLD_SECS).bind(&u).execute(&mut *tx).await?;
    // Freeze: keep only the current browser session, revoke Mini App access.
    sqlx::query("DELETE FROM sessions WHERE user_id=? AND token_hash<>?").bind(&u).bind(t).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM mini_sessions WHERE user_id=? AND token_hash NOT IN (SELECT mini_token_hash FROM mini_bank_sessions WHERE token_hash=?)").bind(&u).bind(t).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM telegram_oidc_grants WHERE telegram_id IN (SELECT telegram_id FROM telegram_links WHERE user_id=?)").bind(&u).execute(&mut *tx).await?;
    sqlx::query("UPDATE developer_keys SET revoked_at=unixepoch() WHERE user_id=? AND revoked_at IS NULL").bind(&u).execute(&mut *tx).await?;
    tx.commit().await?;
    status(pool, t).await
}

pub async fn cancel(pool: &SqlitePool, t: &[u8]) -> Result<Value> {
    let u = auth::user_for_token(pool, t).await?;
    let mut tx = writer(pool).await?;
    if crate::personal::actor(&mut tx, t).await? != u { return Err(Error::Unauthorized); }
    sqlx::query("UPDATE users SET deletion_requested_at=NULL,deletion_due_at=NULL WHERE id=? AND deleted_at IS NULL")
        .bind(&u).execute(&mut *tx).await?;
    tx.commit().await?;
    status(pool, t).await
}

/// Anonymize accounts whose hold has expired. The user row stays because the
/// immutable ledger references it, but the login and personal links are gone.
pub async fn purge_due(pool: &SqlitePool) -> Result<u64> {
    let mut tx = writer(pool).await?;
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM users WHERE deletion_due_at IS NOT NULL AND deletion_due_at<=unixepoch() AND deleted_at IS NULL")
        .fetch_all(&mut *tx).await?;
    for u in &ids {
        sqlx::query("DELETE FROM sessions WHERE user_id=?").bind(u).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM mfa_factors WHERE user_id=?").bind(u).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM mfa_events WHERE user_id=?").bind(u).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM developer_keys WHERE user_id=?").bind(u).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM mini_consents WHERE user_id=?").bind(u).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM telegram_challenges WHERE user_id=?").bind(u).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM telegram_links WHERE user_id=?").bind(u).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM inbox_read WHERE recipient=?").bind(u).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM personal_posting_notes WHERE user_id=?").bind(u).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM market_watchlist WHERE user_id=?").bind(u).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM atm_wallets WHERE user_id=?").bind(u).execute(&mut *tx).await?;
        let mut hex = u.replace('-', "");
        hex.truncate(20);
        sqlx::query("UPDATE users SET username=?,password_hash='$argon2id$deleted',email=NULL,email_verified=0,deleted_at=unixepoch(),deletion_requested_at=NULL,deletion_due_at=NULL WHERE id=?")
            .bind(format!("deleted_{hex}")).bind(u).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(ids.len() as u64)
}
