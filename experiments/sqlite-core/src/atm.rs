//! Simulated ATM cash wallet; no physical money, no new issuance.
use super::*;
use crate::{personal::{actor,value},business::{deposit,balance}};
use serde_json::{Value,json};
pub async fn snapshot(pool:&SqlitePool,t:&[u8])->Result<Value>{let mut tx=pool.begin().await?;let u=actor(&mut tx,t).await?;let v=value(&mut tx,include_str!("../queries/atm_snapshot.sql"),&u).await?;tx.commit().await?;Ok(v)}
pub async fn movement(pool:&SqlitePool,t:&[u8],key:Uuid,machine:&str,direction:&str,n:i64)->Result<Value>{
 if !matches!(direction,"withdraw"|"deposit")||!(100..=100_000_000).contains(&n)||n%100!=0{return Err(Error::Invalid);}
 let mut tx=writer(pool).await?;let u=actor(&mut tx,t).await?;let k=key.to_string();
 let prior:Option<(String,String,String,i64)>=sqlx::query_as("SELECT id,machine,direction,amount FROM atm_moves WHERE actor=? AND idem=?").bind(&u).bind(&k).fetch_optional(&mut *tx).await?;
 if let Some((id,m,d,a))=prior{if m!=machine||d!=direction||a!=n{return Err(Error::IdempotencyConflict);}tx.commit().await?;return Ok(json!({"id":id,"status":"settled","replayed":true}));}
 let (capacity,stock,limit):(i64,i64,i64)=sqlx::query_as("SELECT capacity,stock,daily_limit FROM atm_stock WHERE id=? AND active=1").bind(machine).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
 licensed(&mut tx).await?;let (_,available)=deposit(&mut tx,&u).await?;let wallet:Option<String>=sqlx::query_scalar("SELECT account_id FROM atm_wallets WHERE user_id=?").bind(&u).fetch_optional(&mut *tx).await?;
 if direction=="withdraw"{if n>available{return Err(Error::InsufficientFunds);}if n>stock{return Err(Error::AtmStock);}let used:i64=sqlx::query_scalar("SELECT COALESCE(sum(amount),0) FROM atm_moves WHERE actor=? AND direction='withdraw' AND day=date('now')").bind(&u).fetch_one(&mut *tx).await?;if n>limit.checked_sub(used).ok_or(Error::Limit)?{return Err(Error::Limit);}if wallet.is_none(){let a=id();sqlx::query("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')").bind(&a).execute(&mut *tx).await?;sqlx::query("INSERT INTO atm_wallets VALUES(?,?)").bind(&u).bind(a).execute(&mut *tx).await?;}}
 else{let a=wallet.ok_or(Error::InsufficientCash)?;if balance(&mut tx,&a).await?<n{return Err(Error::InsufficientCash);}if n>capacity.checked_sub(stock).ok_or(Error::AtmCapacity)?{return Err(Error::AtmCapacity);}}
 let mid=id();sqlx::query("INSERT INTO atm_moves(id,actor,idem,machine,direction,amount) VALUES(?,?,?,?,?,?)").bind(&mid).bind(&u).bind(k).bind(machine).bind(direction).bind(n).execute(&mut *tx).await?;tx.commit().await?;Ok(json!({"id":mid,"status":"settled","replayed":false}))
}
