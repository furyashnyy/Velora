//! Browser pairing grants only terminal identification and ordinary invoice creation.
use super::*;

const LIFETIME: i64 = 7 * 24 * 3600;

pub async fn pair(pool: &SqlitePool, key: &str) -> Result<(String, i64)> {
    let suffix = key.strip_prefix("vpos_").ok_or(Error::Unauthorized)?;
    if suffix.len() != 64 || !suffix.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Unauthorized);
    }
    rate(pool, "device_global", 600).await?;
    let token = hex(&random::<32>());
    let mut tx = writer(pool).await?;
    let age = sqlx::query_scalar::<_, i64>(
        "INSERT INTO terminal_web_sessions(token_hash, credential_id, expires_at)
         SELECT ?, id, min(expires_at, unixepoch() + ?) FROM terminal_credentials
         WHERE token_hash=? AND revoked_at IS NULL AND expires_at>unixepoch()
         RETURNING expires_at-unixepoch()",
    )
    .bind(digest(&token)).bind(LIFETIME).bind(digest(key))
    .fetch_optional(&mut *tx).await?.ok_or(Error::Unauthorized)?;
    sqlx::query("DELETE FROM terminal_web_sessions WHERE expires_at<=unixepoch()")
        .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok((token, age))
}

#[derive(sqlx::FromRow)]
struct Register {
    credential: String,
    terminal_id: String,
    merchant: String,
    terminal: String,
    founder: String,
    currency: String,
}

async fn register(tx: &mut Transaction<'_, Sqlite>, token: &str) -> Result<Register> {
    sqlx::query_as(
        "SELECT k.id AS credential, t.id AS terminal_id, c.name AS merchant,
                t.name AS terminal, c.founder, a.currency
         FROM terminal_web_sessions s JOIN terminal_credentials k ON k.id=s.credential_id
         JOIN payment_terminals t ON t.id=k.terminal_id JOIN merchants m ON m.id=t.merchant_id
         JOIN companies c ON c.id=m.company_id JOIN accounts a ON a.id=c.account_id
         WHERE s.token_hash=? AND s.expires_at>unixepoch()
           AND k.revoked_at IS NULL AND k.expires_at>unixepoch()",
    )
    .bind(digest(token)).fetch_optional(&mut **tx).await?.ok_or(Error::Unauthorized)
}

pub async fn info(pool: &SqlitePool, token: &str) -> Result<Value> {
    let mut tx = pool.begin().await?;
    let r = register(&mut tx, token).await?;
    tx.commit().await?;
    Ok(json!({"terminal_id":r.terminal_id, "terminal":r.terminal, "merchant":r.merchant, "currency":r.currency}))
}

pub async fn invoice(pool: &SqlitePool, token: &str, terminal: Uuid, key: Uuid, amount: i64) -> Result<Value> {
    rate(pool, "device_global", 600).await?;
    let mut tx = writer(pool).await?;
    let r = register(&mut tx, token).await?;
    if r.terminal_id != terminal.to_string() {
        return Err(Error::CredentialChanged);
    }
    let result = create_in_tx(&mut tx, &r.founder, key, &r.terminal_id, amount,
                              "Оплата на кассе", Default::default()).await?;
    if result["replayed"] == false {
        audit(&mut tx, &r.credential, "created", result["id"].as_str()).await?;
    }
    tx.commit().await?;
    Ok(result)
}
