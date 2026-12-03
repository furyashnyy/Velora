//! A short-lived, single-use web handoff from an authenticated Telegram owner.
use super::*;

pub const TTL: i64 = 30;
const ACCOUNT: &str = "u.email_verified=1 AND u.email IS NOT NULL AND u.deleted_at IS NULL
 AND u.deletion_due_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)";
type Account = (String, String, i64, Vec<u8>);

fn code_hash(code: &str) -> Vec<u8> {
    auth::digest(&format!("velora:owner-recovery:{code}"))
}

pub async fn eligible(pool: &SqlitePool, owner: i64) -> Result<bool> {
    let found: i64 = sqlx::query_scalar(&format!("SELECT EXISTS(SELECT 1 FROM users u JOIN telegram_links l ON l.user_id=u.id WHERE l.telegram_id=? AND {ACCOUNT})"))
        .bind(owner).fetch_one(pool).await?;
    Ok(found == 1)
}

pub async fn issue(pool: &SqlitePool, owner: i64, owner_token: &str) -> Result<String> {
    auth::rate(pool, &format!("owner-recovery:issue:{owner}"), 4).await?;
    let owner_hash = auth::digest(owner_token);
    let code = format!("V-{}", auth::hex(&auth::random::<12>()));
    let mut tx = writer(pool).await?;
    let row: Option<(String, String, i64, String)> = sqlx::query_as(&format!("SELECT u.id,u.email,l.linked_at,u.password_hash FROM owner_sessions s
        JOIN telegram_links l ON l.telegram_id=s.telegram_id JOIN users u ON u.id=l.user_id
        WHERE s.token_hash=? AND s.telegram_id=? AND s.expires_at>unixepoch() AND {ACCOUNT}"))
        .bind(&owner_hash).bind(owner).fetch_optional(&mut *tx).await?;
    let (uid, email, linked_at, credential) = row.ok_or(Error::Unauthorized)?;
    sqlx::query("INSERT INTO owner_recovery_codes(user_id,owner_session,email,linked_at,credential_hash,code_hash,expires_at)
        VALUES(?,?,?,?,?,?,unixepoch()+?) ON CONFLICT(user_id) DO UPDATE SET owner_session=excluded.owner_session,
        email=excluded.email,linked_at=excluded.linked_at,credential_hash=excluded.credential_hash,
        code_hash=excluded.code_hash,expires_at=excluded.expires_at")
        .bind(&uid).bind(&owner_hash).bind(email).bind(linked_at).bind(auth::digest(&credential)).bind(code_hash(&code)).bind(TTL)
        .execute(&mut *tx).await?;
    record(&mut tx, owner, &uid, "owner_recovery_issued").await?;
    tx.commit().await?;
    Ok(code)
}

pub async fn redeem(pool: &SqlitePool, key: Option<&[u8; 32]>, email: &str, code: &str, mfa: Option<&str>, is_owner: impl Fn(i64)->bool) -> Result<(String,i64)> {
    let email = email_auth::normalize_email(email).ok_or(Error::Unauthorized)?;
    let code = code.trim().to_ascii_lowercase();
    let suffix = code.strip_prefix("v-").ok_or(Error::Unauthorized)?;
    if suffix.len()!=24 || !suffix.bytes().all(|b| b.is_ascii_hexdigit()) { return Err(Error::Unauthorized); }
    auth::rate(pool, "owner-recovery:redeem:global", 60).await?;
    let hash = code_hash(&format!("V-{suffix}"));
    let mut tx = writer(pool).await?;
    let row: Option<Account> = sqlx::query_as(&format!("SELECT u.id,u.password_hash,l.telegram_id,c.credential_hash
        FROM owner_recovery_codes c JOIN users u ON u.id=c.user_id AND u.email=c.email
        JOIN owner_sessions s ON s.token_hash=c.owner_session AND s.expires_at>unixepoch()
        JOIN telegram_links l ON l.user_id=c.user_id AND l.telegram_id=s.telegram_id AND l.linked_at=c.linked_at
        WHERE c.code_hash=? AND c.email=? AND c.expires_at>unixepoch() AND {ACCOUNT}"))
        .bind(&hash).bind(email).fetch_optional(&mut *tx).await?;
    let (uid, credential, owner, credential_digest) = row.ok_or(Error::Unauthorized)?;
    if !is_owner(owner) || auth::digest(&credential)!=credential_digest { return Err(Error::Unauthorized); }
    // Count MFA attempts only after establishing possession of the live recovery code.
    let attempts: i64 = sqlx::query_scalar(include_str!("../queries/throttle.sql"))
        .bind(format!("owner-recovery:mfa:{uid}")).fetch_one(&mut *tx).await?;
    if attempts > 8 { tx.commit().await?; return Err(Error::RateLimited); }
    if let Err(e) = auth::consume(&mut tx, &uid, key, mfa).await {
        // Persist the rate limit for rejected proofs; do not burn the short code.
        tx.commit().await?;
        return Err(e);
    }
    let removed = sqlx::query("DELETE FROM owner_recovery_codes WHERE code_hash=? AND expires_at>unixepoch()")
        .bind(&hash).execute(&mut *tx).await?.rows_affected();
    if removed!=1 { return Err(Error::Unauthorized); }
    let session=auth::hex(&auth::random::<32>());
    sqlx::query("INSERT INTO sessions VALUES(?,?,unixepoch()+?)")
        .bind(auth::digest(&session)).bind(&uid).bind(auth::web_session_ttl()).execute(&mut *tx).await?;
    record(&mut tx,owner,&uid,"owner_recovery_used").await?;
    tx.commit().await?;
    Ok((session,auth::web_session_ttl()))
}

async fn record(tx: &mut Transaction<'_,Sqlite>, owner: i64, user: &str, action: &str) -> Result<()> {
    sqlx::query("INSERT INTO owner_recovery_events(owner_id,user_id,action) VALUES(?,?,?)")
        .bind(owner).bind(user).bind(action).execute(&mut **tx).await?;
    Ok(())
}
