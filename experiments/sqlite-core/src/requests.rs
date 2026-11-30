//! Addressed VLR money requests: no funds move until the payer explicitly confirms.
use super::*;
use crate::{personal::{actor,value},business::{pair,batch,emit,deposit,balance}};
use serde_json::{Value,json};
pub async fn list(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let v=value(&mut tx,include_str!("../queries/requests.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub async fn detail(pool:&SqlitePool,t:&[u8],reference:Uuid)->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let raw:Option<String>=sqlx::query_scalar(include_str!("../queries/request_detail.sql")).bind(u).bind(reference.to_string()).fetch_optional(&mut *tx).await?;tx.commit().await?;serde_json::from_str(&raw.ok_or(Error::NotFound)?).map_err(|_|Error::Invalid)}
pub async fn action(pool:&SqlitePool,t:&[u8],key:Uuid,op:&str,reference:Uuid,n:Option<i64>,note:Option<&str>)->Result<Value>{
 if !matches!(op,"request"|"pay"|"decline"|"cancel_request"){return Err(Error::Invalid);}let r=reference.to_string();let payload=json!([op,r,n,note]);let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let k=key.to_string();
 let prior:Option<(String,String)>=sqlx::query_as("SELECT payload,response FROM money_request_actions WHERE actor=? AND idem=?").bind(&u).bind(&k).fetch_optional(&mut *tx).await?;
 if let Some((p,response))=prior{if serde_json::from_str::<Value>(&p).map_err(|_|Error::Invalid)?!=payload{return Err(Error::IdempotencyConflict);}let mut v:Value=serde_json::from_str(&response).map_err(|_|Error::Invalid)?;v["replayed"]=json!(true);tx.commit().await?;return Ok(v);}
 if matches!(op,"request"|"pay"){licensed(&mut tx).await?;}
 let response=if op=="request"{
  let amount=n.filter(|v|(1..=1_000_000_000).contains(v)).ok_or(Error::Invalid)?;let note=note.filter(|s|s.chars().count()<=120).ok_or(Error::Invalid)?;
  let payer:String=sqlx::query_scalar("SELECT owner_id FROM accounts WHERE id=? AND book='velora' AND currency='SIM:VLR' AND kind='deposit'").bind(&r).fetch_optional(&mut *tx).await?.ok_or(Error::RecipientUnavailable)?;if payer==u{return Err(Error::Invalid);}let(dst,_)=deposit(&mut tx,&u).await?;
  let (active,recent):(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM money_requests WHERE requester=?1 AND status='pending' AND expires_at>unixepoch()),(SELECT count(*) FROM money_requests WHERE requester=?1 AND payer=?2 AND created_at>unixepoch()-86400)").bind(&u).bind(&payer).fetch_one(&mut *tx).await?;if active>=20||recent>=5{return Err(Error::Limit);}
  let rid=id();sqlx::query("INSERT INTO money_requests(id,requester,payer,source,destination,amount,note) VALUES(?,?,?,?,?,?,?)").bind(&rid).bind(&u).bind(payer).bind(&r).bind(dst).bind(amount).bind(note).execute(&mut *tx).await?;json!({"id":rid,"status":"pending"})
 }else{
  if note.is_some()||(op!="pay"&&n.is_some()){return Err(Error::Invalid);}
  let (src,dst,amount,status,expired):(String,String,i64,String,i64)=sqlx::query_as("SELECT source,destination,amount,status,expires_at<=unixepoch() FROM money_requests WHERE id=? AND (CASE WHEN ?='cancel_request' THEN requester ELSE payer END)=?").bind(&r).bind(op).bind(&u).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
  if status!="pending"||expired!=0{return Err(Error::Final);}if op=="pay"{if n!=Some(amount){return Err(Error::Invalid);}if balance(&mut tx,&src).await?<amount{return Err(Error::InsufficientFunds);}batch(&mut tx,&r,&u,"money_request",vec![pair(&src,&dst,amount)]).await?;}
  let next=match op{"pay"=>"paid","decline"=>"declined",_=>"cancelled"};sqlx::query("UPDATE money_requests SET status=?,closed_at=unixepoch() WHERE id=?").bind(next).bind(&r).execute(&mut *tx).await?;json!({"id":r,"status":next})
 };
 sqlx::query("INSERT INTO money_request_actions VALUES(?,?,?,?)").bind(&u).bind(k).bind(payload.to_string()).bind(response.to_string()).execute(&mut *tx).await?;emit(&mut tx,&id(),&format!("extension_{op}"),response.clone()).await?;tx.commit().await?;let mut response=response;response["replayed"]=json!(false);Ok(response)
}
