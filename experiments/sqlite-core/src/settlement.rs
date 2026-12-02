//! RTGS with atomic, multi-book settlement. The raw pair builder is private.
use super::*;
use crate::personal::actor;
use serde_json::{Value,json};
#[derive(Debug)]struct Account{book:String,currency:String,balance:i64}
#[derive(Debug)]struct Reserve{asset:String,liability:String,asset_balance:i64,liability_balance:i64,cb:String}
async fn account(tx:&mut Transaction<'_,Sqlite>,id:&str,owner:Option<&str>)->Result<Account>{let row:Option<(String,String,i64)>=sqlx::query_as("SELECT book,currency,balance FROM account_balances WHERE id=? AND kind='deposit' AND (? IS NULL OR owner_id=?)").bind(id).bind(owner).bind(owner).fetch_optional(&mut **tx).await?;let (book,currency,balance)=row.ok_or(if owner.is_some(){Error::AccountNotFound}else{Error::RecipientUnavailable})?;Ok(Account{book,currency,balance})}
async fn reserve(tx:&mut Transaction<'_,Sqlite>,bank:&str,currency:&str)->Result<Reserve>{let row:Option<(String,String,i64,i64,String)>=sqlx::query_as("SELECT r.asset_id,r.liability_id,a.balance,l.balance,l.book FROM bank_reserve_accounts r JOIN account_balances a ON a.id=r.asset_id JOIN account_balances l ON l.id=r.liability_id JOIN institution_licenses d ON d.institution_id=r.bank_id AND d.kind='deposit' AND d.status='active' JOIN institutions i ON i.id=r.bank_id WHERE r.bank_id=? AND i.currency=?").bind(bank).bind(currency).fetch_optional(&mut **tx).await?;let (asset,liability,asset_balance,liability_balance,cb)=row.ok_or(Error::LicenseUnavailable)?;Ok(Reserve{asset,liability,asset_balance,liability_balance,cb})}
fn pair(book:&str,currency:&str,debit:&str,credit:&str,n:i64)->Value{json!({"id":id(),"book":book,"currency":currency,"debit":debit,"credit":credit,"amount":n})}
/// Existing regulated accounts are VLR-only, as in the original product.
pub async fn open_account(pool:&SqlitePool,t:&[u8],bank:&str)->Result<Value>{let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;reserve(&mut tx,bank,"SIM:VLR").await?;let existing:Option<String>=sqlx::query_scalar("SELECT id FROM accounts WHERE owner_id=? AND book=? AND currency='SIM:VLR' AND kind='deposit'").bind(&u).bind(bank).fetch_optional(&mut *tx).await?;let (a,replayed)=if let Some(a)=existing{(a,true)}else{let a=id();sqlx::query("INSERT INTO accounts(id,book,currency,owner_id,kind) VALUES(?,?,'SIM:VLR',?,'deposit')").bind(&a).bind(bank).bind(&u).execute(&mut *tx).await?;(a,false)};tx.commit().await?;Ok(json!({"id":a,"bank":bank,"replayed":replayed}))}
pub async fn settle(pool:&SqlitePool,t:&[u8],idem:Uuid,src:Uuid,dst:Uuid,n:i64)->Result<Value>{ settle_scoped(pool,t,idem,src,dst,n,false).await }
/// Account references are only allowed for transferring among the sender's accounts.
pub async fn settle_own(pool:&SqlitePool,t:&[u8],idem:Uuid,src:Uuid,dst:Uuid,n:i64)->Result<Value>{ settle_scoped(pool,t,idem,src,dst,n,true).await }
async fn settle_scoped(pool:&SqlitePool,t:&[u8],idem:Uuid,src:Uuid,dst:Uuid,n:i64,own_only:bool)->Result<Value>{if src==dst||!(1..=1_000_000_000_000).contains(&n){return Err(Error::Invalid);}let (key,src,dst)=(idem.to_string(),src.to_string(),dst.to_string());let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;if own_only {let mine:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM accounts WHERE id=? AND owner_id=? AND kind='deposit')").bind(&dst).bind(&u).fetch_one(&mut *tx).await?;if mine==0{return Err(Error::RecipientUnavailable);}}let prior:Option<(String,String,String,i64)>=sqlx::query_as("SELECT id,from_id,to_id,amount FROM rtgs_transfers WHERE actor=? AND idem=?").bind(&u).bind(&key).fetch_optional(&mut *tx).await?;if let Some((id,s,d,amount))=prior{if s!=src||d!=dst||amount!=n{return Err(Error::IdempotencyConflict);}tx.commit().await?;return Ok(json!({"id":id,"status":"settled","replayed":true}));}
 let a=account(&mut tx,&src,Some(&u)).await?;let b=account(&mut tx,&dst,None).await?;if a.currency!="SIM:VLR"{return Err(Error::AccountNotFound);}if b.currency!=a.currency{return Err(Error::RecipientUnavailable);}if a.balance<n{return Err(Error::InsufficientFunds);}let ra=reserve(&mut tx,&a.book,&a.currency).await?;let rb=reserve(&mut tx,&b.book,&b.currency).await?;
 let pairs=if a.book==b.book{vec![pair(&a.book,&a.currency,&src,&dst,n)]}else{if ra.cb!=rb.cb{return Err(Error::LicenseUnavailable);}if ra.asset_balance.checked_neg().ok_or(Error::Invalid)?<n||ra.liability_balance<n{return Err(Error::InsufficientBankReserves);}vec![pair(&a.book,&a.currency,&src,&ra.asset,n),pair(&ra.cb,&a.currency,&ra.liability,&rb.liability,n),pair(&b.book,&b.currency,&rb.asset,&dst,n)]};
 let corr=id();sqlx::query("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'rtgs',?,?)").bind(&corr).bind(&u).bind(serde_json::to_string(&pairs).map_err(|_|Error::Invalid)?).execute(&mut *tx).await?;sqlx::query("INSERT INTO rtgs_transfers(id,actor,idem,from_id,to_id,amount) VALUES(?,?,?,?,?,?)").bind(&corr).bind(&u).bind(&key).bind(&src).bind(&dst).bind(n).execute(&mut *tx).await?;sqlx::query("INSERT INTO outbox(id,event_type,payload) VALUES(?,'rtgs_settled',json_object('transfer_id',?))").bind(&corr).bind(&corr).execute(&mut *tx).await?;tx.commit().await?;Ok(json!({"id":corr,"status":"settled","replayed":false}))
}

/// Only callable after the card transfer module rechecks a sender-owned quote in
/// this very transaction. Preserve the existing journal labels and reserve rules.
pub(crate) async fn card_transfer_in_tx(tx: &mut Transaction<'_, Sqlite>, owner: &str, src: &str, dst: &str, n: i64) -> Result<String> {
    if src == dst || !(1..=1_000_000_000_000).contains(&n) { return Err(Error::Invalid); }
    let a = account(tx, src, Some(owner)).await?;
    let b = account(tx, dst, None).await?;
    if a.currency != b.currency { return Err(Error::RecipientUnavailable); }
    if a.balance < n { return Err(Error::InsufficientFunds); }
    let (event, pairs) = if a.book == b.book {
        ("transfer", vec![pair(&a.book, &a.currency, src, dst, n)])
    } else {
        if a.currency != "SIM:VLR" { return Err(Error::RecipientUnavailable); }
        let ra = reserve(tx, &a.book, &a.currency).await?;
        let rb = reserve(tx, &b.book, &b.currency).await?;
        if ra.cb != rb.cb { return Err(Error::LicenseUnavailable); }
        if ra.asset_balance.checked_neg().ok_or(Error::Invalid)? < n || ra.liability_balance < n {
            return Err(Error::InsufficientBankReserves);
        }
        ("rtgs", vec![pair(&a.book,&a.currency,src,&ra.asset,n),pair(&ra.cb,&a.currency,&ra.liability,&rb.liability,n),pair(&b.book,&b.currency,&rb.asset,dst,n)])
    };
    let corr = id();
    let journal = pairs.last().and_then(|p| p.get("id")).and_then(Value::as_str).ok_or(Error::Invalid)?;
    sqlx::query("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,?,?,?)")
        .bind(&corr).bind(event).bind(owner).bind(serde_json::to_string(&pairs).map_err(|_|Error::Invalid)?)
        .execute(&mut **tx).await?;
    sqlx::query("INSERT INTO outbox(id,event_type,payload) VALUES(?,?,json_object('transfer_id',?,'journal_id',?))")
        .bind(&corr).bind(if event == "rtgs" { "rtgs_settled" } else { "transfer" }).bind(&corr).bind(journal).execute(&mut **tx).await?;
    Ok(corr)
}
