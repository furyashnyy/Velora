use super::{Error, Result, Sqlite, Transaction, Uuid, Value, id, json, reason_text};

#[derive(sqlx::FromRow)]
struct ReturnContext {
    status: String,
    captured: Option<i64>,
    captured_fee: i64,
    fee_bps: i64,
    returned: i64,
    refunded_fee: i64,
    reserve_available: i64,
    merchant_owner: String,
    merchant_account: String,
}
async fn context(tx: &mut Transaction<'_, Sqlite>, payment: &str) -> Result<ReturnContext> {
    sqlx::query_as(
        "SELECT status,captured,captured_fee,fee_bps,returned,refunded_fee,reserve_available,
                merchant_owner,merchant_account FROM control_payment_return_context WHERE id=?",
    ).bind(payment).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)
}
fn return_values(p: &ReturnContext, amount: i64) -> Result<(i64, i64)> {
    let captured = p.captured.ok_or(Error::Final)?;
    let total = p.returned.checked_add(amount).ok_or(Error::Invalid)?;
    if p.status != "captured" || !(1..=1_000_000_000_000).contains(&amount) || total > captured {
        return Err(Error::Final);
    }
    let cumulative_fee = if total == captured {
        p.captured_fee
    } else {
        p.captured_fee.min((total * p.fee_bps + 5000) / 10000)
    };
    let fee = cumulative_fee.checked_sub(p.refunded_fee).ok_or(Error::Invalid)?;
    if !(0..=amount).contains(&fee) {
        return Err(Error::Invalid);
    }
    Ok((fee, p.reserve_available.min(amount-fee)))
}
async fn spending_check(tx: &mut Transaction<'_, Sqlite>, merchant: &str, required: i64) -> Result<()> {
    let funds: i64 = sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=?")
        .bind(merchant).fetch_one(&mut **tx).await?;
    if funds < required { return Err(Error::InsufficientFunds); }
    Ok(())
}
fn result(id: &str, payment: &str, amount: i64, replayed: bool) -> Value {
    json!({"id":id,"payment_id":payment,"status":"completed","amount_minor":amount.to_string(),"replayed":replayed})
}
async fn make_refund(
    tx: &mut Transaction<'_, Sqlite>, source: &str, actor: &str, payment: &str, amount: i64, key: &str, reason: &str,
) -> Result<Value> {
    let prior: Option<(String, String, i64, String)> = sqlx::query_as(
        "SELECT id,payment_id,amount,reason FROM control_payment_returns WHERE source=? AND actor=? AND idempotency_key=?",
    ).bind(source).bind(actor).bind(key).fetch_optional(&mut **tx).await?;
    if let Some((id,old_payment,old_amount,old_reason)) = prior {
        if old_payment!=payment || old_amount!=amount || old_reason!=reason {
            return Err(Error::IdempotencyConflict);
        }
        return Ok(result(&id,payment,amount,true));
    }
    let p=context(tx,payment).await?;
    let (fee,draw)=return_values(&p,amount)?;
    spending_check(tx,&p.merchant_account,amount-fee-draw).await?;
    let id=id();
    sqlx::query(
        "INSERT INTO control_payment_returns(id,payment_id,kind,source,actor,idempotency_key,amount,fee,reserve_draw,reason,single_payer_credit)
         VALUES(?,?,'refund',?,?,?,?,?,?,?,1)",
    ).bind(&id).bind(payment).bind(source).bind(actor).bind(key).bind(amount).bind(fee).bind(draw).bind(reason)
      .execute(&mut **tx).await?;
    Ok(result(&id,payment,amount,false))
}

pub async fn refund_in_tx(
    tx: &mut Transaction<'_, Sqlite>, actor: &str, payment: Uuid, amount: i64, key: Uuid, reason: &str,
) -> Result<Value> {
    if !(1..=1_000_000_000_000).contains(&amount) || key.is_nil() { return Err(Error::Invalid); }
    make_refund(tx,"control",actor,&payment.to_string(),amount,&key.to_string(),reason_text(reason)?).await
}

/// A publisher still using the historical full-refund endpoint can return
/// exactly the amount that remains after administrative refunds/chargebacks.
pub(crate) async fn finish_network_refund_in_tx(
    tx: &mut Transaction<'_, Sqlite>, actor: &str, payment: &str,
) -> Result<Option<Value>> {
    let p=context(tx,payment).await?;
    if p.merchant_owner!=actor {return Err(Error::NotFound);}
    if p.returned==0 {return Ok(None);}
    let captured=p.captured.ok_or(Error::Final)?;
    let left=captured-p.returned;
    if left>0 {
        make_refund(tx,"network",actor,payment,left,payment,"Refund remaining payment").await?;
    }
    Ok(Some(json!({"id":payment,"status":"refunded","captured_amount_minor":captured.to_string(),"replayed":left==0})))
}

pub async fn open_dispute_in_tx(
    tx: &mut Transaction<'_, Sqlite>, actor: &str, payment: Uuid, amount: i64, reason: &str,
) -> Result<Value> {
    let reason=reason_text(reason)?;
    let payment=payment.to_string();
    let p=context(tx,&payment).await?;
    return_values(&p,amount)?;
    let has_dispute: bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM control_disputes WHERE payment_id=?)")
        .bind(&payment).fetch_one(&mut **tx).await?;
    if has_dispute { return Err(Error::Duplicate); }
    let id=id();
    sqlx::query("INSERT INTO control_disputes(id,payment_id,opened_by,reason,amount) VALUES(?,?,?,?,?)")
        .bind(&id).bind(&payment).bind(actor).bind(reason).bind(amount).execute(&mut **tx).await?;
    Ok(json!({"id":id,"payment_id":payment,"status":"open"}))
}

pub async fn add_dispute_evidence_in_tx(
    tx: &mut Transaction<'_, Sqlite>, actor: &str, dispute: Uuid, evidence: &str,
) -> Result<Value> {
    let evidence=evidence.trim();
    if !(4..=2000).contains(&evidence.chars().count()) || evidence.chars().any(|c| c.is_control() && c!='\n') {
        return Err(Error::Invalid);
    }
    let dispute=dispute.to_string();
    let (decided,n):(bool,i64)=sqlx::query_as(
       "SELECT EXISTS(SELECT 1 FROM control_dispute_decisions c WHERE c.dispute_id=d.id),
             (SELECT count(*) FROM control_dispute_evidence e WHERE e.dispute_id=d.id)
        FROM control_disputes d WHERE d.id=?",
    ).bind(&dispute).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)?;
    if decided {return Err(Error::Final);}
    if n>=100 {return Err(Error::Limit);}
    let id=id();
    sqlx::query("INSERT INTO control_dispute_evidence(id,dispute_id,actor,evidence) VALUES(?,?,?,?)")
        .bind(&id).bind(&dispute).bind(actor).bind(evidence).execute(&mut **tx).await?;
    Ok(json!({"id":id,"dispute_id":dispute}))
}

pub async fn decide_dispute_in_tx(
    tx: &mut Transaction<'_, Sqlite>, actor: &str, dispute: Uuid, outcome: &str, reason: &str,
) -> Result<Value> {
    let reason=reason_text(reason)?;
    if !matches!(outcome,"upheld"|"rejected") {return Err(Error::Invalid);}
    let dispute=dispute.to_string();
    let (payment,amount,decided):(String,i64,bool)=sqlx::query_as(
        "SELECT d.payment_id,d.amount,EXISTS(SELECT 1 FROM control_dispute_decisions c WHERE c.dispute_id=d.id)
         FROM control_disputes d WHERE d.id=?",
    ).bind(&dispute).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)?;
    if decided {return Err(Error::Final);}
    if outcome=="upheld" {
        let p=context(tx,&payment).await?;
        let (fee,draw)=return_values(&p,amount)?;
        spending_check(tx,&p.merchant_account,amount-fee-draw).await?;
    }
    let id=id();
    sqlx::query("INSERT INTO control_dispute_decisions(dispute_id,id,actor,outcome,reason) VALUES(?,?,?,?,?)")
        .bind(&dispute).bind(&id).bind(actor).bind(outcome).bind(reason).execute(&mut **tx).await?;
    Ok(json!({"id":id,"dispute_id":dispute,"status":outcome}))
}
