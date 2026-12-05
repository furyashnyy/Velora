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
               actor: &str) -> Result<Value> {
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
         VALUES (?,?,?,NULL,?,?)",
    ).bind(bank).bind(next.version).bind(actor).bind(next.enabled).bind(next.hold_seconds).execute(&mut **tx).await?;
    Ok(projection(next))
}

pub async fn managed(pool: &SqlitePool, token: &[u8], bank: &str, change: Option<Settings>) -> Result<Value> {
    let mut tx = if change.is_some() { writer(pool).await? } else { pool.begin().await? };
    let user = checked_owner(&mut tx,token,bank).await?;
    let value = match change {
        Some(change) => write(&mut tx,bank,change,&user).await?,
        None => projection(read(&mut tx,bank).await?),
    };
    tx.commit().await?;
    Ok(value)
}

// The caller must enforce the dedicated owner role, scoped MFA, reason and
// audit in this transaction. Never accepts an arbitrary issuer; ordinary bank
// owners continue using their existing bank-owned policy API.
pub async fn platform_policy(tx: &mut Transaction<'_,Sqlite>) -> Result<Settings> {
    read(tx,"velora").await
}
pub async fn apply_platform_preview(
    tx:&mut Transaction<'_,Sqlite>,actor:&str,before:Settings,change:Settings
)->Result<Value>{
    let current=platform_policy(tx).await?;
    if current.version!=before.version || current.enabled!=before.enabled || current.hold_seconds!=before.hold_seconds
        || change.version!=before.version {
        return Err(Error::Final);
    }
    write(tx,"velora",change,actor).await
}
