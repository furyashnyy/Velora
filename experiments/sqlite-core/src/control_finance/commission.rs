use super::{Error, Result, Sqlite, Transaction, Uuid, Value, json, reason_text};

/// Only audited control actions may call this, in the same writer transaction
/// after revalidating their administrative session and permissions.
pub async fn configure_allocation_in_tx(
    tx:&mut Transaction<'_,Sqlite>, actor:&str, merchant:Uuid,
    issuer_bps:i64, operations_bps:i64, version:i64, reason:&str,
) -> Result<Value> {
    let reason=reason_text(reason)?;
    if !(0..=10000).contains(&issuer_bps) || !(0..=10000).contains(&operations_bps)
       || issuer_bps+operations_bps>10000 || version<0 {
        return Err(Error::Invalid);
    }
    let merchant=merchant.to_string();
    let current:Option<i64>=sqlx::query_scalar("SELECT version FROM control_commission_allocation_policies WHERE id=?")
        .bind(&merchant).fetch_optional(&mut **tx).await?;
    if current.ok_or(Error::NotFound)?!=version {
        return Err(Error::IdempotencyConflict);
    }
    let next=version.checked_add(1).ok_or(Error::Limit)?;
    sqlx::query("INSERT INTO control_commission_policy_versions(merchant_id,version,issuer_bps,operations_bps,actor,reason)
                 VALUES(?,?,?,?,?,?)")
       .bind(&merchant).bind(next).bind(issuer_bps).bind(operations_bps).bind(actor).bind(reason)
       .execute(&mut **tx).await?;
    Ok(json!({"id":merchant,"version":next,"issuer_bps":issuer_bps,"operations_bps":operations_bps}))
}
