//! SQLite Velora Pay. Payment action triggers implement the ledger and state machine.
use super::*;
use crate::{personal::{actor,value},business::balance};
use serde_json::{Value,json};
async fn acquiring(tx:&mut Transaction<'_,Sqlite>)->Result<()> {
 let active:i64=sqlx::query_scalar("SELECT count(*) FROM institution_licenses WHERE institution_id='velora' AND kind='acquiring' AND status='active'").fetch_one(&mut **tx).await?;
 if active!=1{return Err(Error::LicenseUnavailable);} Ok(())
}
async fn terms(tx:&mut Transaction<'_,Sqlite>)->Result<(i64,i64,i64)>{Ok(sqlx::query_as("SELECT (SELECT value FROM settings WHERE key='network_tariff_version'),(SELECT value FROM settings WHERE key='merchant_fee_minor'),(SELECT value FROM settings WHERE key='terminal_fee_minor')").fetch_one(&mut **tx).await?)}
fn result(id:&str,status:&str,replayed:bool)->Value{json!({"id":id,"status":status,"replayed":replayed})}
pub async fn quote(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;actor(&mut tx,t).await?;let(v,m,n)=terms(&mut tx).await?;tx.commit().await?;Ok(json!({"version":v,"merchant_fee_minor":m.to_string(),"terminal_fee_minor":n.to_string(),"currency":"SIM:VLR"}))}
pub async fn merchants(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let v=value(&mut tx,include_str!("../queries/merchants.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub async fn register_merchant(pool:&SqlitePool,t:&[u8],key:Uuid,company:Uuid,version:i64)->Result<Value>{
 let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let k=key.to_string();let c=company.to_string();
 let account:String=sqlx::query_scalar("SELECT account_id FROM companies WHERE id=? AND founder=?").bind(&c).bind(&u).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
 let prior:Option<(String,String,i64)>=sqlx::query_as("SELECT id,idem,tariff_version FROM merchants WHERE company_id=?").bind(&c).fetch_optional(&mut *tx).await?;
 if let Some((mid,old,v))=prior{if old!=k||v!=version{return Err(Error::Duplicate);}tx.commit().await?;return Ok(json!({"id":mid,"replayed":true}));}
 let(v,fee,_)=terms(&mut tx).await?;if v!=version{return Err(Error::TariffChanged);}acquiring(&mut tx).await?;if balance(&mut tx,&account).await?<fee{return Err(Error::InsufficientFunds);}
 let mid=id();sqlx::query("INSERT INTO merchants(id,company_id,idem,fee,tariff_version) VALUES(?,?,?,?,?)").bind(&mid).bind(&c).bind(k).bind(fee).bind(v).execute(&mut *tx).await?;tx.commit().await?;Ok(json!({"id":mid,"replayed":false}))
}
pub async fn register_terminal(pool:&SqlitePool,t:&[u8],key:Uuid,merchant:Uuid,version:i64,name:&str)->Result<Value>{
 let name=name.trim();if !(1..=64).contains(&name.chars().count())||name.chars().any(char::is_control){return Err(Error::Invalid);}
 let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let k=key.to_string();let m=merchant.to_string();
 let account:String=sqlx::query_scalar("SELECT c.account_id FROM merchants m JOIN companies c ON c.id=m.company_id WHERE m.id=? AND c.founder=?").bind(&m).bind(&u).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
 let prior:Option<(String,String,i64)>=sqlx::query_as("SELECT id,name,tariff_version FROM payment_terminals WHERE merchant_id=? AND idem=?").bind(&m).bind(&k).fetch_optional(&mut *tx).await?;
 if let Some((tid,old,v))=prior{if old!=name||v!=version{return Err(Error::IdempotencyConflict);}tx.commit().await?;return Ok(json!({"id":tid,"replayed":true}));}
 let count:i64=sqlx::query_scalar("SELECT count(*) FROM payment_terminals WHERE merchant_id=?").bind(&m).fetch_one(&mut *tx).await?;if count>=50{return Err(Error::Limit);}
 let(v,_,fee)=terms(&mut tx).await?;if v!=version{return Err(Error::TariffChanged);}acquiring(&mut tx).await?;if balance(&mut tx,&account).await?<fee{return Err(Error::InsufficientFunds);}
 let tid=id();sqlx::query("INSERT INTO payment_terminals(id,merchant_id,idem,name,fee,tariff_version) VALUES(?,?,?,?,?,?)").bind(&tid).bind(m).bind(k).bind(name).bind(fee).bind(v).execute(&mut *tx).await?;tx.commit().await?;Ok(json!({"id":tid,"replayed":false}))
}
pub(crate) async fn terminal_owner(tx:&mut Transaction<'_,Sqlite>,terminal:&str,u:&str)->Result<()> {
 let n:i64=sqlx::query_scalar("SELECT count(*) FROM payment_terminals t JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id WHERE t.id=? AND c.founder=?").bind(terminal).bind(u).fetch_one(&mut **tx).await?;if n!=1{return Err(Error::NotFound);}Ok(())
}
#[derive(Clone, Copy, Default)]
pub struct HoldOptions {
 pub seconds: Option<i64>,
 pub verification_only: bool,
 pub card_authorization: bool,
}
fn created(pid:&str,status:&str,replayed:bool,hold:HoldOptions,hold_expires_at:Option<i64>,captured:Option<i64>)->Value {
 let mut v=result(pid,status,replayed);
 v["authorization_hold_seconds"]=json!(hold.seconds);
 v["verification_only"]=json!(hold.verification_only);
 v["hold_expires_at"]=json!(hold_expires_at);
 v["card_authorization"]=json!(hold.card_authorization);
 v["captured_amount_minor"]=json!(captured.map(|n|n.to_string()));
 v
}
pub(crate) async fn create_in_tx(tx:&mut Transaction<'_,Sqlite>,u:&str,key:Uuid,terminal:&str,n:i64,description:&str,hold:HoldOptions)->Result<Value>{
 let description=description.trim();if !(1..=1_000_000_000_000).contains(&n)||!(1..=120).contains(&description.chars().count())||description.chars().any(char::is_control){return Err(Error::Invalid);}
 if hold.seconds.is_some_and(|s| !(60..=3600).contains(&s))||(hold.verification_only&&hold.seconds.is_none())||(hold.card_authorization&&(hold.verification_only||hold.seconds.is_some())){return Err(Error::Invalid);}
 terminal_owner(tx,terminal,u).await?;let k=key.to_string();
 let prior:Option<(String,i64,String,String,Option<i64>,bool,bool,Option<i64>,Option<i64>)>=sqlx::query_as("SELECT id,amount,description,CASE WHEN (SELECT fully_refunded FROM control_payment_return_display d WHERE d.id=payment_intents.id) THEN 'refunded' ELSE status END,authorization_hold_seconds,verification_only,card_authorization,CASE WHEN buyer IS NOT NULL THEN COALESCE(hold_expires_at,expires_at) END,(SELECT a.captured_amount FROM payment_actuals a WHERE a.id=payment_intents.id) FROM payment_intents WHERE terminal_id=? AND idem=?").bind(terminal).bind(&k).fetch_optional(&mut **tx).await?;
 if let Some((pid,amount,desc,status,seconds,verification_only,card_authorization,expires,captured))=prior{if amount!=n||desc!=description||seconds!=hold.seconds||verification_only!=hold.verification_only||card_authorization!=hold.card_authorization{return Err(Error::IdempotencyConflict);}return Ok(created(&pid,&status,true,hold,expires,captured));}
 acquiring(tx).await?;let pid=id();sqlx::query("INSERT INTO payment_intents(id,terminal_id,idem,amount,description,authorization_hold_seconds,verification_only,card_authorization) VALUES(?,?,?,?,?,?,?,?)").bind(&pid).bind(terminal).bind(k).bind(n).bind(description).bind(hold.seconds).bind(hold.verification_only).bind(hold.card_authorization).execute(&mut **tx).await?;Ok(created(&pid,"pending",false,hold,None,None))
}
pub async fn create(pool:&SqlitePool,t:&[u8],key:Uuid,terminal:Uuid,n:i64,description:&str,hold:HoldOptions)->Result<Value>{let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let v=create_in_tx(&mut tx,&u,key,&terminal.to_string(),n,description,hold).await?;tx.commit().await?;Ok(v)}
fn transition_result(id:&str,status:&str,replayed:bool,captured:Option<i64>)->Value {
 let mut v=result(id,status,replayed);
 if let Some(n)=captured{v["captured_amount_minor"]=json!(n.to_string());}
 v
}
#[derive(sqlx::FromRow)]
struct Payment {status:String,amount:i64,expired:i64,verification_only:bool,card_authorization:bool,buyer:Option<String>,card_id:Option<String>,merchant_owner:String,merchant_account:String}
pub(crate) async fn step_in_tx(tx:&mut Transaction<'_,Sqlite>,u:Option<&str>,pid:&str,action:&str,card:Option<Uuid>,expected:Option<i64>)->Result<Value>{
 step_with_method(tx,u,pid,action,card,expected,payment_fees::Method::Card).await
}
async fn step_with_method(tx:&mut Transaction<'_,Sqlite>,u:Option<&str>,pid:&str,action:&str,card:Option<Uuid>,expected:Option<i64>,method:payment_fees::Method)->Result<Value>{
 let p:Payment=sqlx::query_as("SELECT status,amount,COALESCE(hold_expires_at,expires_at)<=unixepoch() AS expired,verification_only,card_authorization,buyer,card_id,merchant_owner,merchant_account FROM payment_context WHERE id=?").bind(pid).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)?;
 let c=card.map(|v|v.to_string());let mut fee_snapshot=None;let mut issuer_hold_seconds=None;let mut capture_amount=None;let next=match action{"authorize"=>"authorized","capture"=>"captured","refund"=>"refunded","cancel"=>"cancelled","expire"=>"expired",_=>return Err(Error::Invalid)};
 if action=="authorize"{
  let u=u.ok_or(Error::Unauthorized)?;let c=c.as_deref().ok_or(Error::Invalid)?;
  let allowed:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users u WHERE u.id=? AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id))").bind(u).fetch_one(&mut **tx).await?;
  if !allowed{return Err(Error::Unauthorized);}
  if expected!=Some(p.amount){return Err(Error::Invalid);}if p.buyer.as_deref()==Some(u)&&p.card_id.as_deref()==Some(c){
   let (captured,full):(Option<i64>,bool)=sqlx::query_as(
      "SELECT a.captured_amount,d.fully_refunded FROM payment_actuals a
       JOIN control_payment_return_display d ON d.id=a.id WHERE a.id=?")
      .bind(pid).fetch_one(&mut **tx).await?;
   return Ok(transition_result(pid,if full{"refunded"}else{&p.status},true,captured));
  }
  if p.status!="pending"||p.expired!=0{return Err(Error::Final);}fast_pay_control::check_payment_link_in_tx(tx,pid,u).await?;let (account,book,enabled,seconds):(String,String,bool,i64)=sqlx::query_as(
      "SELECT c.account_id,c.book,COALESCE(i.enabled,1),COALESCE(i.hold_seconds,900)
       FROM payment_eligible_cards c LEFT JOIN issuer_authorization_settings i ON i.bank_id=c.book WHERE c.id=? AND c.owner_id=?"
  ).bind(c).bind(u).fetch_optional(&mut **tx).await?.ok_or(Error::CardUnavailable)?;
  if method==payment_fees::Method::FastPay{fast_pay_control::check_route_in_tx(tx,&book).await?;}
  if p.card_authorization {
    if !enabled{return Err(Error::PreauthorizationDisabled);}
    issuer_hold_seconds=Some(seconds);
  }
  let active:i64=sqlx::query_scalar("SELECT count(*) FROM institution_licenses WHERE institution_id='velora' AND kind IN ('acquiring','card_issuance') AND status='active'").fetch_one(&mut **tx).await?;
  if active!=2{return Err(Error::LicenseUnavailable);}
  if balance(tx,&account).await?<p.amount{return Err(Error::InsufficientFunds);}
  if book!="velora"{
    let enough:bool=sqlx::query_scalar(
      "SELECT a.balance<=-? AND l.balance>=? FROM payment_issuer_routes r
       JOIN account_balances a ON a.id=r.issuer_asset JOIN account_balances l ON l.id=r.issuer_liability WHERE r.bank_id=?"
    ).bind(p.amount).bind(p.amount).bind(&book).fetch_one(&mut **tx).await?;
    if !enough{return Err(Error::InsufficientBankReserves);}
  }
  fee_snapshot=Some(payment_fees::authorization_fee(tx,pid,method,p.amount).await?);
 }else{
  if c.is_some()||(action!="capture"&&expected.is_some()){return Err(Error::Invalid);}match action{"expire"=>{if u.is_some()||p.expired==0||!matches!(p.status.as_str(),"pending"|"authorized"){return Err(Error::Final);}},"cancel"=>{if u.is_none()||(u!=Some(p.merchant_owner.as_str())&&u!=p.buyer.as_deref()){return Err(Error::NotFound);}},_=>{if u!=Some(p.merchant_owner.as_str()){return Err(Error::NotFound);}}}
  let captured:Option<i64>=sqlx::query_scalar("SELECT captured_amount FROM payment_actuals WHERE id=?").bind(pid).fetch_one(&mut **tx).await?;
  let prior:i64=sqlx::query_scalar("SELECT count(*) FROM payment_actions WHERE payment_id=? AND action=?").bind(pid).bind(next).fetch_one(&mut **tx).await?;
  if prior!=0{
    if action=="capture" && expected.is_some() && expected!=captured{return Err(Error::IdempotencyConflict);}
    return Ok(transition_result(pid,&p.status,true,captured));
  }
  if (action=="capture"&&(p.status!="authorized"||p.expired!=0||p.verification_only))||(action=="refund"&&p.status!="captured")||(action=="cancel"&&!matches!(p.status.as_str(),"pending"|"authorized")){return Err(Error::Final);}
  if action=="capture"{
    let amount=expected.unwrap_or(p.amount);
    if amount<1||amount>p.amount||(!p.card_authorization&&amount!=p.amount){return Err(Error::Invalid);}
    capture_amount=Some(amount);
  }
  if action=="refund" {
    let u=u.ok_or(Error::Unauthorized)?;
    if let Some(result)=control_finance::finish_network_refund_in_tx(tx,u,pid).await? { return Ok(result); }
    let (fee,rolling):(i64,i64)=sqlx::query_as("SELECT captured_fee,reserve_available FROM control_payment_return_context WHERE id=?")
        .bind(pid).fetch_one(&mut **tx).await?;
    if balance(tx,&p.merchant_account).await?<captured.ok_or(Error::Invalid)?-fee-rolling{return Err(Error::InsufficientFunds);}
  }

 }
 sqlx::query("INSERT INTO payment_actions(id,payment_id,action,actor,card_id,expected_amount,payment_method,fee_bps,fee_minor,capture_amount,issuer_hold_seconds) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
  .bind(id()).bind(pid).bind(next).bind(u).bind(c).bind(if action=="authorize"{expected}else{None})
  .bind(fee_snapshot.map(|_|method.as_str())).bind(fee_snapshot.map(|(bps,_)|bps)).bind(fee_snapshot.map(|(_,fee)|fee).unwrap_or(0)).bind(capture_amount).bind(issuer_hold_seconds).execute(&mut **tx).await?;
 let next=if action=="authorize"&&control_finance::capture_on_authorize_in_tx(tx,pid).await?{"captured"}else{next};
 let captured:Option<i64>=sqlx::query_scalar("SELECT captured_amount FROM payment_actuals WHERE id=?").bind(pid).fetch_one(&mut **tx).await?;
 Ok(transition_result(pid,next,false,captured))
}
pub async fn step(pool:&SqlitePool,t:&[u8],pid:Uuid,action:&str,card:Option<Uuid>,expected:Option<i64>)->Result<Value>{if action=="expire"{return Err(Error::Invalid);}let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let v=step_in_tx(&mut tx,Some(&u),&pid.to_string(),action,card,expected).await?;tx.commit().await?;Ok(v)}
/// Fast Pay is a separate flow; a normal web token cannot opt into its tariff.
pub async fn authorize_fast_pay(pool:&SqlitePool,token:&[u8],pid:Uuid,card:Uuid,amount:i64)->Result<Value>{
    let mut tx=writer(pool).await?;
    let u=actor(&mut tx,token).await?;
    let mini:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM mini_bank_sessions b JOIN mini_sessions s ON s.token_hash=b.mini_token_hash WHERE b.token_hash=? AND s.user_id=? AND s.expires_at>unixepoch())")
        .bind(token).bind(&u).fetch_one(&mut *tx).await?;
    if !mini{return Err(Error::ScopeDenied);}
    let v=step_with_method(&mut tx,Some(&u),&pid.to_string(),"authorize",Some(card),Some(amount),payment_fees::Method::FastPay).await?;
    tx.commit().await?;
    Ok(v)
}
pub async fn expire(pool:&SqlitePool)->Result<usize>{let mut tx=writer(pool).await?;let r=expire_tx(&mut tx).await?;tx.commit().await?;Ok(r)}
pub(crate) async fn expire_tx(tx:&mut Transaction<'_,Sqlite>)->Result<usize>{let ids:Vec<String>=sqlx::query_scalar("SELECT id FROM payment_intents WHERE status IN ('pending','authorized') AND COALESCE(hold_expires_at,expires_at)<=unixepoch() ORDER BY COALESCE(hold_expires_at,expires_at),id LIMIT 100").fetch_all(&mut **tx).await?;for p in &ids{step_in_tx(tx,None,p,"expire",None,None).await?;}Ok(ids.len())}
pub async fn list(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let v=value(&mut tx,include_str!("../queries/payment_list.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub async fn detail(pool:&SqlitePool,t:&[u8],pid:Uuid)->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let raw:Option<String>=sqlx::query_scalar(include_str!("../queries/payment_detail.sql")).bind(u).bind(pid.to_string()).fetch_optional(&mut *tx).await?;tx.commit().await?;serde_json::from_str(&raw.ok_or(Error::NotFound)?).map_err(|_|Error::Invalid)}

/// Resolve a VelCard within its owner's authenticated checkout and authorize atomically.
pub async fn authorize_number(pool:&SqlitePool,t:&[u8],pid:Uuid,number:&str,cvv:&str,expected:i64)->Result<Value>{
    let number=crate::card_transfers::normalize_number(number).ok_or(Error::CardUnavailable)?;
    let mut tx=writer(pool).await?;
    let u=actor(&mut tx,t).await?;
    let card:String=sqlx::query_scalar(
        "SELECT vc.id FROM virtual_card_numbers n JOIN virtual_cards vc ON vc.id=n.card_id WHERE n.number=? AND vc.owner_id=?")
        .bind(number).bind(&u).fetch_optional(&mut *tx).await?.ok_or(Error::CardUnavailable)?;
    let card=Uuid::parse_str(&card).map_err(|_|Error::Invalid)?;
    // Check credentials even for a replay, before any payment/ledger mutation.
    crate::card_cvv::verify(&mut tx, card, cvv).await?;
    let v=step_in_tx(&mut tx,Some(&u),&pid.to_string(),"authorize",Some(card),Some(expected)).await?;
    tx.commit().await?;
    Ok(v)
}

/// Paginated read model for a seller; never includes purchases by the seller.
pub async fn merchant_payments(
    pool: &SqlitePool, token: &[u8], terminal: Option<Uuid>, status: Option<&str>,
    search: Option<&str>, before: Option<(i64, Uuid)>, limit: u32, with_summary: bool,
) -> Result<Value> {
    let mut tx = pool.begin().await?;
    let owner = actor(&mut tx, token).await?;
    let raw: String = sqlx::query_scalar(include_str!("../queries/merchant_payments.sql"))
        .bind(owner)
        .bind(terminal.map(|id| id.to_string()))
        .bind(status)
        .bind(search)
        .bind(before.map(|(at, _)| at))
        .bind(before.map(|(_, id)| id.to_string()))
        .bind(i64::from(limit.clamp(1, 50)) + 1)
        .bind(with_summary)
        .fetch_one(&mut *tx).await?;
    tx.commit().await?;
    let mut value: Value = serde_json::from_str(&raw).map_err(|_| Error::Invalid)?;
    let items = value["items"].as_array_mut().ok_or(Error::Invalid)?;
    let cursor = if items.len() > limit.clamp(1, 50) as usize {
        items.pop();
        let last = items.last().ok_or(Error::Invalid)?;
        json!(format!("{}:{}", last["created_epoch"].as_i64().ok_or(Error::Invalid)?,
            last["id"].as_str().ok_or(Error::Invalid)?))
    } else { Value::Null };
    value["next_cursor"] = cursor;
    Ok(value)
}
