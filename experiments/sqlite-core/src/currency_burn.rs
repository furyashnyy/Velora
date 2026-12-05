//! Explicit, irreversible destruction of simulated funds, not a card or a payment.
use super::*;
use crate::card_transfers::transfer_actor;
use serde_json::{json,Value};

/// This leading-zero, 17-digit sentinel fails ordinary FictiPAN validation.
pub const NUMBER: &str = "00000000000000001";

pub fn targets(raw: &str) -> bool {
    raw.len() <= 32 && raw.bytes().filter(|b| !matches!(b, b' ' | b'-')).eq(NUMBER.bytes())
}

type Source = (String, String, i64, String, String, String, String, i64);
async fn source(tx: &mut Transaction<'_,Sqlite>, actor: &str, from: &str, amount: i64) -> Result<Source> {
    let src: Source = sqlx::query_as("SELECT a.book,a.currency,a.balance,r.asset,r.liability,r.cb,r.equity,
        liability.balance - CASE WHEN a.book='velora' AND a.currency='SIM:VLR' THEN COALESCE((SELECT sum(amount) FROM payment_external_holds),0) ELSE 0 END
        FROM account_balances a JOIN institution_licenses d ON d.institution_id=a.book AND d.kind='deposit' AND d.status='active'
        JOIN currency_burn_routes r ON r.book=a.book AND r.currency=a.currency
        JOIN account_balances liability ON liability.id=r.liability
        WHERE a.id=? AND a.owner_id=? AND a.kind='deposit'")
        .bind(from).bind(actor).fetch_optional(&mut **tx).await?.ok_or(Error::AccountNotFound)?;
    if amount < 1 { return Err(Error::Invalid); }
    if src.2 < amount { return Err(Error::InsufficientFunds); }
    if src.7 < amount { return Err(Error::InsufficientBankReserves); }
    Ok(src)
}

async fn total(tx: &mut Transaction<'_,Sqlite>, currency: &str) -> Result<u128> {
    let n: Option<String> = sqlx::query_scalar("SELECT total_minor FROM currency_burn_totals WHERE currency=?")
        .bind(currency).fetch_optional(&mut **tx).await?;
    n.as_deref().unwrap_or("0").parse().map_err(|_| Error::Invalid)
}

pub async fn quote(pool: &SqlitePool, token: &[u8], from: Uuid, amount: i64) -> Result<Value> {
    let mut tx = writer(pool).await?;
    let actor = transfer_actor(&mut tx, token).await?;
    let from = from.to_string();
    let (_, currency, _, _, _, _, _, _) = source(&mut tx, &actor, &from, amount).await?;
    let id = id();
    sqlx::query("DELETE FROM currency_burn_quotes WHERE expires_at<=unixepoch()").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO currency_burn_quotes(id,actor,session_hash,from_id,amount,expires_at) VALUES(?,?,?,?,?,unixepoch()+300)")
        .bind(&id).bind(actor).bind(token).bind(from).bind(amount).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"kind":"currency_burn","quote_id":id,"currency":currency,"amount_minor":amount.to_string(),"fee_minor":"0","expires_in":300}))
}

fn pair(book:&str,currency:&str,debit:&str,credit:&str,amount:i64)->Value {
    json!({"id":id(),"book":book,"currency":currency,"debit":debit,"credit":credit,"amount":amount})
}

pub async fn confirm(pool: &SqlitePool, token: &[u8], key: Uuid, quote: Uuid) -> Result<Value> {
    let mut tx = writer(pool).await?;
    let actor = transfer_actor(&mut tx, token).await?;
    let (key, quote) = (key.to_string(), quote.to_string());
    let old: Option<(String,String,Vec<u8>,String,i64,String)> = sqlx::query_as(
        "SELECT r.id,r.quote_id,r.session_hash,a.currency,r.amount,r.total_after_minor
         FROM currency_burn_receipts r JOIN accounts a ON a.id=r.from_id WHERE r.actor=? AND r.idem=?")
        .bind(&actor).bind(&key).fetch_optional(&mut *tx).await?;
    if let Some((id, previous, session, currency, amount, total)) = old {
        if previous != quote || session.as_slice() != token { return Err(Error::IdempotencyConflict); }
        tx.commit().await?;
        return Ok(receipt(&id,&currency,amount,&total,true));
    }
    let ordinary: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM card_transfer_receipts WHERE actor=? AND idem=?)")
        .bind(&actor).bind(&key).fetch_one(&mut *tx).await?;
    if ordinary != 0 { return Err(Error::IdempotencyConflict); }
    let (from, amount): (String,i64) = sqlx::query_as("SELECT from_id,amount FROM currency_burn_quotes WHERE id=? AND actor=? AND session_hash=? AND expires_at>unixepoch()")
        .bind(&quote).bind(&actor).bind(token).fetch_optional(&mut *tx).await?.ok_or(Error::RecipientUnavailable)?;
    let (book,currency,_,asset,liability,cb,equity,_) = source(&mut tx, &actor, &from, amount).await?;
    let after = total(&mut tx,&currency).await?.checked_add(amount as u128).ok_or(Error::Limit)?.to_string();
    let id = id();
    sqlx::query("INSERT INTO currency_burn_receipts(id,actor,session_hash,idem,quote_id,from_id,amount,total_after_minor) VALUES(?,?,?,?,?,?,?,?)")
        .bind(&id).bind(&actor).bind(token).bind(key).bind(&quote).bind(&from).bind(amount).bind(&after)
        .execute(&mut *tx).await?;
    let pairs = json!([pair(&book,&currency,&from,&asset,amount),pair(&cb,&currency,&liability,&equity,amount)]);
    sqlx::query("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'currency_burn',?,?)")
        .bind(&id).bind(&actor).bind(pairs.to_string()).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO currency_burn_totals(currency,total_minor) VALUES(?,?) ON CONFLICT(currency) DO UPDATE SET total_minor=excluded.total_minor")
        .bind(&currency).bind(&after).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM currency_burn_quotes WHERE id=?").bind(quote).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(receipt(&id,&currency,amount,&after,false))
}

fn receipt(id: &str, currency: &str, amount: i64, total: &str, replayed: bool) -> Value {
    json!({"id":id,"status":"burned","kind":"currency_burn","currency":currency,"amount_minor":amount.to_string(),"total_burned_minor":total,"replayed":replayed})
}
