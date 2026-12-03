//! Shop-owned estimated authorization defaults. Existing invoices retain their own terms.
use super::*;

#[derive(Clone, Copy, Debug, sqlx::FromRow)]
pub struct Setting {
    pub enabled: bool,
    pub amount_minor: Option<i64>,
    pub version: i64,
}

async fn read(
    tx: &mut Transaction<'_, Sqlite>,
    merchant: &str,
    owner: &str,
) -> Result<Setting> {
    sqlx::query_as(
        "SELECT COALESCE(s.enabled,1) AS enabled,s.amount_minor,COALESCE(s.version,0) AS version
         FROM merchants m JOIN companies c ON c.id=m.company_id
         JOIN users u ON u.id=c.founder
         LEFT JOIN merchant_authorization_settings s ON s.merchant_id=m.id
         WHERE m.id=? AND c.founder=? AND u.deleted_at IS NULL
           AND u.deletion_requested_at IS NULL
           AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)",
    )
    .bind(merchant)
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Error::NotFound)
}

pub async fn get(pool: &SqlitePool, token: &[u8], merchant: Uuid) -> Result<Setting> {
    let mut tx = pool.begin().await?;
    let owner = personal::actor(&mut tx, token).await?;
    let setting = read(&mut tx, &merchant.to_string(), &owner).await?;
    tx.commit().await?;
    Ok(setting)
}

pub async fn configure(
    pool: &SqlitePool,
    token: &[u8],
    merchant: Uuid,
    proposed: Setting,
) -> Result<Setting> {
    if proposed.version < 0
        || proposed
            .amount_minor
            .is_some_and(|n| !(1..=1_000_000_000_000).contains(&n))
    {
        return Err(Error::Invalid);
    }
    let merchant = merchant.to_string();
    let mut tx = writer(pool).await?;
    let owner = personal::actor(&mut tx, token).await?;
    let current = read(&mut tx, &merchant, &owner).await?;
    if current.version != proposed.version {
        return Err(Error::Final);
    }
    let version = current.version.checked_add(1).ok_or(Error::Limit)?;
    sqlx::query(
        "INSERT INTO merchant_authorization_settings (merchant_id,enabled,amount_minor,version)
         VALUES (?,?,?,?)
         ON CONFLICT(merchant_id) DO UPDATE SET enabled=excluded.enabled,
             amount_minor=excluded.amount_minor,version=excluded.version,updated_at=unixepoch()",
    )
    .bind(&merchant)
    .bind(proposed.enabled)
    .bind(proposed.amount_minor)
    .bind(version)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO merchant_authorization_events (merchant_id,version,actor,enabled,amount_minor)
         VALUES (?,?,?,?,?)",
    )
    .bind(&merchant)
    .bind(version)
    .bind(&owner)
    .bind(proposed.enabled)
    .bind(proposed.amount_minor)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Setting {
        version,
        ..proposed
    })
}
