//! Bank-scoped controls for future estimated card authorizations.
use super::*;
use serde_json::{Value,json};

#[derive(Clone, Copy)]
pub struct Settings {
    pub enabled: bool,
    pub hold_seconds: i64,
    pub version: i64,
}

async fn read(tx: &mut Transaction<'_, Sqlite>, bank: &str) -> Result<Settings> {
    let (enabled, hold_seconds, version) = sqlx::query_as(
        "SELECT enabled,hold_seconds,version FROM issuer_authorization_settings WHERE bank_id=?",
    ).bind(bank).fetch_optional(&mut **tx).await?.unwrap_or((true,900,0));
    Ok(Settings { enabled, hold_seconds, version })
}

fn projection(s: Settings) -> Value {
    json!({ "enabled": s.enabled, "hold_seconds": s.hold_seconds, "version": s.version })
}

async fn checked_owner(tx: &mut Transaction<'_, Sqlite>, token: &[u8], bank: &str) -> Result<String> {
    let user = personal::actor(tx,token).await?;
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM bank_management_roles r
         JOIN institutions i ON i.id=r.bank AND i.kind='commercial_bank'
         JOIN users u ON u.id=r.user_id
         WHERE r.bank=? AND r.user_id=? AND r.role='owner'
          AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL
          AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id))",
    ).bind(bank).bind(&user).fetch_one(&mut **tx).await?;
    if !allowed || bank=="velora" { return Err(Error::ScopeDenied); }
    Ok(user)
}

async fn write(tx: &mut Transaction<'_, Sqlite>, bank: &str, change: Settings,
               actor: Option<&str>, telegram_owner: Option<i64>) -> Result<Value> {
    if !(60..=3600).contains(&change.hold_seconds) || change.hold_seconds%60!=0
        || !(0..1_000_000_000).contains(&change.version) {
        return Err(Error::Invalid);
    }
    let old = read(tx,bank).await?;
    if change.version!=old.version { return Err(Error::Final); }
    if change.enabled==old.enabled && change.hold_seconds==old.hold_seconds {
        return Ok(projection(old));
    }
    let next = Settings { version: change.version+1, ..change };
    sqlx::query(
        "INSERT INTO issuer_authorization_settings (bank_id,enabled,hold_seconds,version) VALUES (?,?,?,?)
         ON CONFLICT(bank_id) DO UPDATE SET enabled=excluded.enabled,hold_seconds=excluded.hold_seconds,
              version=excluded.version,updated_at=unixepoch()",
    ).bind(bank).bind(next.enabled).bind(next.hold_seconds).bind(next.version).execute(&mut **tx).await?;
    sqlx::query(
        "INSERT INTO issuer_authorization_setting_events (bank_id,version,actor,telegram_owner,enabled,hold_seconds)
         VALUES (?,?,?,?,?,?)",
    ).bind(bank).bind(next.version).bind(actor).bind(telegram_owner).bind(next.enabled).bind(next.hold_seconds).execute(&mut **tx).await?;
    Ok(projection(next))
}

pub async fn managed(pool: &SqlitePool, token: &[u8], bank: &str, change: Option<Settings>) -> Result<Value> {
    let mut tx = if change.is_some() { writer(pool).await? } else { pool.begin().await? };
    let user = checked_owner(&mut tx,token,bank).await?;
    let value = match change {
        Some(change) => write(&mut tx,bank,change,Some(&user),None).await?,
        None => projection(read(&mut tx,bank).await?),
    };
    tx.commit().await?;
    Ok(value)
}

/// Used only from platform owners' verified Telegram admin sessions.
pub async fn platform(pool: &SqlitePool, token: &str, owner: i64, change: Option<Settings>) -> Result<Value> {
    let mut tx = if change.is_some() { writer(pool).await? } else { pool.begin().await? };
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM owner_sessions WHERE token_hash=? AND telegram_id=? AND expires_at>unixepoch())",
    ).bind(auth::digest(token)).bind(owner).fetch_one(&mut *tx).await?;
    if !allowed || owner<1 { return Err(Error::Unauthorized); }
    let value = match change {
        Some(change) => write(&mut tx,"velora",change,None,Some(owner)).await?,
        None => projection(read(&mut tx,"velora").await?),
    };
    tx.commit().await?;
    Ok(value)
}
