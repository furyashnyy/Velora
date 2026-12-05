//! Estimated authorization amounts belong to a single merchant terminal.
use super::*;

pub async fn get(pool: &SqlitePool, token: &[u8], terminal: Uuid) -> Result<Option<i64>> {
    let mut tx = pool.begin().await?;
    let owner = personal::actor(&mut tx, token).await?;
    let terminal = terminal.to_string();
    network::terminal_owner(&mut tx, &terminal, &owner).await?;
    let amount = sqlx::query_scalar(
        "SELECT amount_minor FROM terminal_authorization_defaults WHERE terminal_id=?",
    )
    .bind(terminal)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(amount)
}

pub async fn configure(
    pool: &SqlitePool,
    token: &[u8],
    terminal: Uuid,
    amount: Option<i64>,
) -> Result<Option<i64>> {
    if amount.is_some_and(|n| !(1..=1_000_000_000_000).contains(&n)) {
        return Err(Error::Invalid);
    }
    let mut tx = writer(pool).await?;
    let owner = personal::actor(&mut tx, token).await?;
    let terminal = terminal.to_string();
    network::terminal_owner(&mut tx, &terminal, &owner).await?;
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users u WHERE u.id=? AND u.deleted_at IS NULL
         AND u.deletion_requested_at IS NULL
         AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id))",
    )
    .bind(owner)
    .fetch_one(&mut *tx)
    .await?;
    if !active {
        return Err(Error::ScopeDenied);
    }
    match amount {
        Some(n) => {
            sqlx::query(
                "INSERT INTO terminal_authorization_defaults (terminal_id,amount_minor) VALUES (?,?)
                 ON CONFLICT(terminal_id) DO UPDATE SET amount_minor=excluded.amount_minor",
            )
            .bind(terminal)
            .bind(n)
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM terminal_authorization_defaults WHERE terminal_id=?")
                .bind(terminal)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(amount)
}
