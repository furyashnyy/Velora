//! Company formation, company movements and card lifecycle on SQLite.
//! All authorization and writes share the same writer transaction.
use super::*;
use crate::personal::{actor,value};
use serde_json::{Value,json};
const TREASURY:&str="00000000-0000-4000-8000-000000000005";
pub(crate) fn pair(src:&str,dst:&str,n:i64)->Value{json!({"id":id(),"book":"velora","currency":"SIM:VLR","debit":src,"credit":dst,"amount":n})}
pub(crate) async fn batch(tx:&mut Transaction<'_,Sqlite>,corr:&str,u:&str,event:&str,pairs:Vec<Value>)->Result<()> {
 sqlx::query("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,?,?,?)").bind(corr).bind(event).bind(u).bind(Value::Array(pairs).to_string()).execute(&mut **tx).await?;Ok(())
}
pub(crate) async fn emit(tx:&mut Transaction<'_,Sqlite>,corr:&str,event:&str,payload:Value)->Result<()> {
 sqlx::query("INSERT INTO outbox(id,event_type,payload) VALUES(?,?,?)").bind(corr).bind(event).bind(payload.to_string()).execute(&mut **tx).await?;Ok(())
}
async fn terms(tx:&mut Transaction<'_,Sqlite>)->Result<(i64,i64,i64)>{
 let row:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT value FROM settings WHERE key='company_fee_minor'),(SELECT value FROM settings WHERE key='company_capital_minor'),(SELECT value FROM settings WHERE key='company_tariff_version')").fetch_one(&mut **tx).await?;Ok(row)
}
pub(crate) async fn deposit(tx:&mut Transaction<'_,Sqlite>,u:&str)->Result<(String,i64)>{
 sqlx::query_as("SELECT id,balance FROM account_balances WHERE owner_id=? AND book='velora' AND currency='SIM:VLR' AND kind='deposit'").bind(u).fetch_optional(&mut **tx).await?.ok_or(Error::AccountNotFound)
}
pub(crate) async fn balance(tx:&mut Transaction<'_,Sqlite>,a:&str)->Result<i64>{sqlx::query_scalar("SELECT balance FROM account_balances WHERE id=?").bind(a).fetch_optional(&mut **tx).await?.ok_or(Error::AccountNotFound)}
async fn read(pool:&SqlitePool,t:&[u8],q:&str)->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let v=value(&mut tx,q,&u).await?;tx.commit().await?;Ok(v)}
pub async fn company_quote(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;actor(&mut tx,t).await?;let (fee,capital,version)=terms(&mut tx).await?;let total=fee.checked_add(capital).ok_or(Error::Invalid)?;tx.commit().await?;Ok(json!({"currency":"SIM:VLR","version":version,"fee_minor":fee.to_string(),"capital_minor":capital.to_string(),"total_minor":total.to_string()}))}
pub async fn establish(pool:&SqlitePool,t:&[u8],key:Uuid,name:&str,version:i64)->Result<Value>{
 let name=name.trim();if !(3..=64).contains(&name.chars().count())||name.chars().any(char::is_control){return Err(Error::Invalid);}
 let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let key=key.to_string();let name_key=name.to_lowercase();
 let prior:Option<(String,String,i64)>=sqlx::query_as("SELECT id,name,tariff_version FROM companies WHERE founder=? AND idempotency_key=?").bind(&u).bind(&key).fetch_optional(&mut *tx).await?;
 if let Some((cid,n,v))=prior{if n!=name||v!=version{return Err(Error::IdempotencyConflict);}tx.commit().await?;return Ok(json!({"id":cid,"status":"active","replayed":true}));}
 let (fee,capital,v)=terms(&mut tx).await?;if v!=version{return Err(Error::TariffChanged);}
 let exists:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM companies WHERE name_key=?)").bind(&name_key).fetch_one(&mut *tx).await?;if exists!=0{return Err(Error::Duplicate);}
 let (src,available)=deposit(&mut tx,&u).await?;if available<fee.checked_add(capital).ok_or(Error::Invalid)?{return Err(Error::InsufficientFunds);}
 let cid=id();let a=id();sqlx::query("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')").bind(&a).execute(&mut *tx).await?;
 sqlx::query("INSERT INTO companies(id,founder,name,name_key,account_id,idempotency_key,tariff_version,fee,capital) VALUES(?,?,?,?,?,?,?,?,?)").bind(&cid).bind(&u).bind(name).bind(&name_key).bind(&a).bind(&key).bind(v).bind(fee).bind(capital).execute(&mut *tx).await?;
 batch(&mut tx,&cid,&u,"company_formation",vec![pair(&src,TREASURY,fee),pair(&src,&a,capital)]).await?;
 emit(&mut tx,&cid,"company_established",json!({"company_id":cid,"founder":u})).await?;tx.commit().await?;Ok(json!({"id":cid,"status":"active","replayed":false}))
}
pub async fn companies(pool:&SqlitePool,t:&[u8])->Result<Value>{read(pool,t,include_str!("../queries/companies.sql")).await}
pub async fn company_move(pool:&SqlitePool,t:&[u8],key:Uuid,company:Uuid,direction:&str,counterparty:Uuid,n:i64)->Result<Value>{
 if !matches!(direction,"contribution"|"payment")||!(1..=1_000_000_000_000).contains(&n){return Err(Error::Invalid);}
 let (k,c,p)=(key.to_string(),company.to_string(),counterparty.to_string());let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;
 let ca:String=sqlx::query_scalar("SELECT account_id FROM companies WHERE id=? AND founder=?").bind(&c).bind(&u).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
 let prior:Option<(String,String,String,String,i64)>=sqlx::query_as("SELECT id,company_id,direction,counterparty,amount FROM company_movements WHERE actor=? AND idem=?").bind(&u).bind(&k).fetch_optional(&mut *tx).await?;
 if let Some((i,oc,od,op,on))=prior{if oc!=c||od!=direction||op!=p||on!=n{return Err(Error::IdempotencyConflict);}tx.commit().await?;return Ok(json!({"id":i,"status":"settled","replayed":true}));}
 let ok:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM accounts WHERE id=? AND kind='deposit' AND book='velora' AND currency='SIM:VLR' AND (?='payment' OR owner_id=?))").bind(&p).bind(direction).bind(&u).fetch_one(&mut *tx).await?;if ok==0{return Err(Error::RecipientUnavailable);}
 let (src,dst,event)=if direction=="payment"{(&ca,&p,"company_payment")}else{(&p,&ca,"company_contribution")};if balance(&mut tx,src).await?<n{return Err(Error::InsufficientFunds);}
 let mid=id();batch(&mut tx,&mid,&u,event,vec![pair(src,dst,n)]).await?;
 sqlx::query("INSERT INTO company_movements(id,company_id,actor,idem,direction,counterparty,amount) VALUES(?,?,?,?,?,?,?)").bind(&mid).bind(&c).bind(&u).bind(k).bind(direction).bind(p).bind(n).execute(&mut *tx).await?;
 emit(&mut tx,&mid,event,json!({"company_id":c,"movement_id":mid})).await?;tx.commit().await?;Ok(json!({"id":mid,"status":"settled","replayed":false}))
}
pub async fn company_history(pool:&SqlitePool,t:&[u8],company:Uuid)->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let c=company.to_string();let owned:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM companies WHERE id=? AND founder=?)").bind(&c).bind(&u).fetch_one(&mut *tx).await?;if owned==0{return Err(Error::NotFound);}let raw:String=sqlx::query_scalar(include_str!("../queries/company_history.sql")).bind(u).bind(c).fetch_one(&mut *tx).await?;tx.commit().await?;serde_json::from_str(&raw).map_err(|_|Error::Invalid)}
async fn card_license(tx:&mut Transaction<'_,Sqlite>)->Result<bool>{let n:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='card_issuance' AND status='active')").fetch_one(&mut **tx).await?;Ok(n==1)}
async fn card_event(tx:&mut Transaction<'_,Sqlite>,u:&str,c:&str,action:&str,v:i64)->Result<()> {let e=id();sqlx::query("INSERT INTO card_events(id,card_id,actor,action,version) VALUES(?,?,?,?,?)").bind(&e).bind(c).bind(u).bind(action).bind(v).execute(&mut **tx).await?;let (event,payload)=if action=="issued"{("card_issued",json!({"card_id":c}))}else{("card_status_changed",json!({"card_id":c,"status":action,"version":v}))};emit(tx,&e,event,payload).await}
pub async fn cards(pool:&SqlitePool,t:&[u8])->Result<Value>{read(pool,t,include_str!("../queries/cards.sql")).await}
/// Payment systems own the list of currencies they settle. Cards are backed by a deposit account in that currency.
pub fn card_network_currency(network:&str,currency:&str)->bool{matches!((network,currency),("velora","SIM:VLR")|("nova","SIM:NVA")|("elion","SIM:ELN"))}
pub async fn card_detail(pool:&SqlitePool,t:&[u8],card:Uuid)->Result<Value>{
 let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let c=card.to_string();
 let raw:Option<String>=sqlx::query_scalar(include_str!("../queries/card_detail.sql")).bind(&c).bind(&u).fetch_optional(&mut *tx).await?;
 tx.commit().await?;serde_json::from_str(&raw.ok_or(Error::NotFound)?).map_err(|_|Error::Invalid)
}
pub async fn issue_card(pool:&SqlitePool,t:&[u8],key:Uuid,design:&str,network:&str,currency:&str)->Result<Value>{
 issue_card_in_bank(pool,t,key,design,network,currency,"velora",false).await
}
pub async fn issue_card_in_bank(pool:&SqlitePool,t:&[u8],key:Uuid,design:&str,network:&str,currency:&str,bank:&str,multicurrency:bool)->Result<Value>{
 if !matches!(design,"azure"|"midnight"|"lilac")||!card_network_currency(network,currency)||(multicurrency&&(bank!="velora"||network!="velora"||currency!="SIM:VLR")){return Err(Error::Invalid);}let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let key=key.to_string();
 let prior:Option<(String,String,String,String,String,bool)>=sqlx::query_as("SELECT c.id,c.design,c.network,c.currency,a.book,EXISTS(SELECT 1 FROM virtual_multicurrency_cards m WHERE m.card_id=c.id) FROM virtual_cards c JOIN accounts a ON a.id=c.account_id WHERE c.owner_id=? AND c.issue_key=?").bind(&u).bind(&key).fetch_optional(&mut *tx).await?;if let Some((c,d,n,cur,b,m))=prior{if d!=design||n!=network||cur!=currency||b!=bank||m!=multicurrency{return Err(Error::IdempotencyConflict);}tx.commit().await?;return Ok(json!({"id":c,"replayed":true}));}
 let a:String=sqlx::query_scalar("SELECT a.id FROM accounts a JOIN institutions i ON i.id=a.book JOIN institution_licenses l ON l.institution_id=i.id AND l.kind='deposit' AND l.status='active' WHERE a.owner_id=? AND a.kind='deposit' AND a.book=? AND a.currency=? AND (a.book='velora' OR (a.currency='SIM:VLR' AND i.kind='commercial_bank' AND EXISTS(SELECT 1 FROM bank_reserve_accounts r WHERE r.bank_id=a.book)))").bind(&u).bind(bank).bind(currency).fetch_optional(&mut *tx).await?.ok_or(Error::AccountNotFound)?;
 if !card_license(&mut tx).await?{return Err(Error::LicenseUnavailable);}let count:i64=sqlx::query_scalar("SELECT count(*) FROM virtual_cards WHERE owner_id=? AND status<>'closed'").bind(&u).fetch_one(&mut *tx).await?;if count>=5{return Err(Error::Limit);}
 let c=id();sqlx::query("INSERT INTO virtual_cards(id,owner_id,account_id,issue_key,design,network,currency) VALUES(?,?,?,?,?,?,?)").bind(&c).bind(&u).bind(a).bind(key).bind(design).bind(network).bind(currency).execute(&mut *tx).await?;if multicurrency {sqlx::query("INSERT INTO virtual_multicurrency_cards(card_id) VALUES(?)").bind(&c).execute(&mut *tx).await?;}card_event(&mut tx,&u,&c,"issued",1).await?;tx.commit().await?;Ok(json!({"id":c,"replayed":false}))
}
pub async fn change_card(pool:&SqlitePool,t:&[u8],card:Uuid,v:i64,status:&str)->Result<Value>{if !matches!(status,"active"|"frozen"|"closed"){return Err(Error::Invalid);}let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let c=card.to_string();let (old,version,expired):(String,i64,i64)=sqlx::query_as("SELECT status,version,expires_at<=unixepoch() FROM virtual_cards WHERE id=? AND owner_id=?").bind(&c).bind(&u).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;if version!=v{return Err(Error::CardVersionChanged);}if old==status{tx.commit().await?;return Ok(json!({"id":c,"status":status,"version":v}));}if old=="closed"||(status=="active"&&(expired!=0||!card_license(&mut tx).await?)){return Err(Error::CardUnavailable);}if status=="active"&&sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM admin_card_locks WHERE card_id=?)").bind(&c).fetch_one(&mut *tx).await?!=0{return Err(Error::CardUnavailable);}let next=v.checked_add(1).ok_or(Error::Invalid)?;sqlx::query("UPDATE virtual_cards SET status=?,version=? WHERE id=? AND owner_id=? AND version=?").bind(status).bind(next).bind(&c).bind(&u).bind(v).execute(&mut *tx).await?;card_event(&mut tx,&u,&c,status,next).await?;tx.commit().await?;Ok(json!({"id":c,"status":status,"version":next}))}

/// Records the ordinary immutable card and outbox events within the caller's
/// validated control transaction, honoring the existing card version guard.
pub async fn close_card_via_control(
 tx: &mut Transaction<'_,Sqlite>, actor_id:&str, card:Uuid, version:i64,
)->Result<Value>{
    let c=card.to_string();
    let (state,current):(String,i64)=sqlx::query_as("SELECT status,version FROM virtual_cards WHERE id=?")
        .bind(&c).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)?;
    if current!=version{return Err(Error::CardVersionChanged);}
    if state=="closed"{return Err(Error::CardUnavailable);}
    let next=version.checked_add(1).ok_or(Error::Invalid)?;
    sqlx::query("UPDATE virtual_cards SET status='closed',version=?2 WHERE id=?1 AND version=?3")
        .bind(&c).bind(next).bind(version).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO control_card_closures(card_id,version,actor_id) VALUES(?,?,?)")
        .bind(&c).bind(next).bind(actor_id).execute(&mut **tx).await?;
    card_event(tx,actor_id,&c,"closed",next).await?;
    Ok(json!({"id":c,"version":next,"status":"closed"}))
}
