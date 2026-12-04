//! Simulated acquiring treasury. Control API callers authorize scoped actions
//! and write the administrative event in the same writer transaction.
use super::{Error, Result, id};
use serde_json::{Value,json};
use sqlx::{Sqlite, Transaction};
use uuid::Uuid;
mod returns;
mod commission;
pub use commission::configure_allocation_in_tx;
mod schedule;
pub use schedule::{auto_capture_policy_in_tx,payout_schedule_in_tx,PayoutSchedule};
pub(crate) use schedule::{capture_on_authorize_in_tx,payouts_due_in_tx};
pub use returns::{add_dispute_evidence_in_tx,decide_dispute_in_tx,open_dispute_in_tx,refund_in_tx};
pub(crate) use returns::finish_network_refund_in_tx;

pub(super) fn reason_text(reason: &str) -> Result<&str> {
    let reason = reason.trim();
    if !(4..=240).contains(&reason.chars().count()) || reason.chars().any(char::is_control) {
        return Err(Error::Invalid);
    }
    Ok(reason)
}

pub async fn reserve_policy_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &str,
    merchant: Uuid,
    bps: i64,
    hold_seconds: i64,
    reason: &str,
) -> Result<Value> {
    let reason = reason_text(reason)?;
    if !(0..=10000).contains(&bps) || !(60..=7776000).contains(&hold_seconds) {
        return Err(Error::Invalid);
    }
    let merchant = merchant.to_string();
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM merchants WHERE id=?)")
        .bind(&merchant).fetch_one(&mut **tx).await?;
    if !exists {
        return Err(Error::NotFound);
    }
    sqlx::query("INSERT INTO control_reserve_policies(merchant_id,basis_points,hold_seconds,changed_by,reason)
                 VALUES(?,?,?,?,?) ON CONFLICT(merchant_id) DO UPDATE SET
                 basis_points=excluded.basis_points,hold_seconds=excluded.hold_seconds,
                 changed_by=excluded.changed_by,reason=excluded.reason,changed_at=excluded.changed_at")
        .bind(&merchant).bind(bps).bind(hold_seconds).bind(actor).bind(reason)
        .execute(&mut **tx).await?;
    Ok(json!({"id":merchant,"basis_points":bps,"hold_seconds":hold_seconds}))
}

pub async fn payout_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    actor: &str,
    merchant: Uuid,
    amount: i64,
    key: Uuid,
    reason: &str,
) -> Result<Value> {
    let reason = reason_text(reason)?;
    if !(1..=1_000_000_000_000).contains(&amount) || key.is_nil() {
        return Err(Error::Invalid);
    }
    let merchant = merchant.to_string();
    let key = key.to_string();
    let prior: Option<(String,String,i64,String)> = sqlx::query_as(
        "SELECT id,merchant_id,amount,reason FROM control_payouts WHERE actor=? AND idempotency_key=?",
    ).bind(actor).bind(&key).fetch_optional(&mut **tx).await?;
    if let Some((id,old_merchant,old_amount,old_reason))=prior {
        if old_merchant!=merchant || old_amount!=amount || old_reason!=reason {
            return Err(Error::IdempotencyConflict);
        }
        return Ok(json!({"id":id,"status":"completed","amount_minor":amount.to_string(),"replayed":true}));
    }
    let (destination,balance):(String,i64)=sqlx::query_as(
        "SELECT d.id,b.balance FROM merchants m JOIN companies c ON c.id=m.company_id
         JOIN users u ON u.id=c.founder
         JOIN accounts d ON d.owner_id=u.id AND d.kind='deposit' AND d.book='velora' AND d.currency='SIM:VLR'
         JOIN account_balances b ON b.id=c.account_id
         WHERE m.id=? AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
           AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)",
    ).bind(&merchant).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)?;
    if balance<amount {
        return Err(Error::InsufficientFunds);
    }
    let id=id();
    sqlx::query("INSERT INTO control_payouts(id,merchant_id,actor,idempotency_key,destination_id,amount,reason)
                 VALUES(?,?,?,?,?,?,?)")
        .bind(&id).bind(&merchant).bind(actor).bind(key).bind(destination).bind(amount).bind(reason)
        .execute(&mut **tx).await?;
    Ok(json!({"id":id,"status":"completed","amount_minor":amount.to_string(),"replayed":false}))
}

pub(crate) async fn release_due_in_tx(tx: &mut Transaction<'_, Sqlite>) -> Result<usize> {
    let n=sqlx::query(
        "INSERT INTO control_reserve_releases(payment_id,id,cause)
         SELECT r.payment_id,'release:'||r.payment_id,'matured'
         FROM control_reserves r LEFT JOIN control_reserve_releases x ON x.payment_id=r.payment_id
         WHERE x.id IS NULL AND r.release_at<=unixepoch()
         ORDER BY r.release_at,r.payment_id LIMIT 100",
    ).execute(&mut **tx).await?.rows_affected();
    Ok(n as usize)
}

/// Called by the control API after dual permission and payload validation.
pub struct PayoutRow {
    pub merchant: Uuid,
    pub amount_minor: i64,
}

/// All rows belong to one writer transaction and the caller audits the aggregate.
/// Exact retry remaps each merchant to its original independent payout key.
/// A rejected row rolls back the entire batch before returning.
pub async fn bulk_payout_in_tx(
    tx: &mut Transaction<'_, Sqlite>, actor: &str, rows: &[PayoutRow], key: Uuid, reason: &str,
) -> Result<Value> {
    use sha2::{Digest,Sha256};
    let reason=reason_text(reason)?;
    if rows.is_empty() || rows.len()>25 || key.is_nil() {return Err(Error::Invalid);}
    let mut seen=std::collections::BTreeSet::new();
    if rows.iter().any(|r|!seen.insert(r.merchant) || !(1..=1_000_000_000_000).contains(&r.amount_minor)) {
        return Err(Error::Invalid);
    }
    use sqlx::Acquire;
    let mut batch=tx.begin().await?;
    let mut payouts=Vec::with_capacity(rows.len());
    for r in rows {
        let hash=Sha256::new().chain_update(b"velora-payout-batch-v1").chain_update(key.as_bytes())
            .chain_update(r.merchant.as_bytes()).finalize();
        let mut bytes=[0u8;16];bytes.copy_from_slice(&hash[..16]);
        bytes[6]=(bytes[6]&0x0f)|0x80;bytes[8]=(bytes[8]&0x3f)|0x80;
        let outcome=payout_in_tx(&mut batch,actor,r.merchant,r.amount_minor,Uuid::from_bytes(bytes),reason).await;
        match outcome {
            Ok(payout)=>payouts.push(payout),
            Err(error)=>{batch.rollback().await?;return Err(error);}
        }
    }
    batch.commit().await?;
    Ok(json!({"payouts":payouts}))
}
